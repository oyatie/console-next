// SPDX-License-Identifier: LicenseRef-Proprietary
//! The bank transfer file of an approved run. The preview (JSON) shows each transfer's bank and
//! last four digits; the file (CSV) carries the account numbers, opened from the sealed store only
//! while it is written and audited with it. A person with no account on file, or with one the
//! employee has not confirmed where the tenant requires that, is left out with the reason.
use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use console_hr_adapter_postgres::bank_account::transfer::{masked_for, open_all, sealed_for};
use console_hr_domain::import::rrn_value::RrnVault;
use console_kernel_core::{KernelError, OrgId, UserId};
use console_payroll_adapter_postgres::exports::{
    BankTransferBatch, BankTransferExclusion, load_bank_transfer_batch_in_tx, sha256_hex,
};
use console_platform_authz::Feature;
use console_platform_authz::access::{Domain, Level, NodeKind, NodeRef, action_group};
use console_platform_authz::cedar_pbac::visible::load_facts;
use console_platform_db::with_audits;
use console_settings_adapter_postgres::resolve_in_tx;
use console_settings_domain::{SettingKey, SettingValue};
use serde_json::json;
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::access::{require_pay_export_in_tx, require_run_in_tx};
use crate::exports::{
    ExportPayload, ExportQuery, build_response, parse_purpose, require_exports_toggle,
};
use crate::exports_format::bank_transfer_csv;
use crate::lifecycle::audit_event;
use crate::{PayrollRestState, RestError, principal_from_headers};

/// The file holds account numbers: the tenant's `bank:export` on top of the pay grants. The masked
/// preview needs the pay grants only.
async fn require_bank_export_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
) -> Result<(), RestError> {
    let facts = load_facts(tx, org, *actor.as_uuid())
        .await
        .map_err(RestError::from_kernel)?;
    let tenant = NodeRef {
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    };
    let allowed = facts
        .authorize(&action_group(Domain::Bank, Level::Export), tenant)
        .map_err(|e| RestError::unavailable(format!("bank grant decision unavailable: {e}")))?;
    if allowed {
        Ok(())
    } else {
        Err(RestError::from_kernel(KernelError::forbidden(
            "the bank transfer file requires bank:export access",
        )))
    }
}

/// The tenant's bank transfer policy: whether the employee must confirm an account before payroll
/// pays into it, and the file layout.
async fn transfer_policy(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
) -> Result<(bool, &'static str), RestError> {
    let now: OffsetDateTime = sqlx::query_scalar("SELECT now()")
        .fetch_one(tx.as_mut())
        .await
        .map_err(console_platform_db::DbError::from)?;
    let keys = [
        SettingKey::PayrollBankTransferRequireConfirmation,
        SettingKey::PayrollBankTransferFormat,
    ];
    let resolved = resolve_in_tx(tx.as_mut(), org, &keys, None, now)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "bank transfer policy resolution failed");
            RestError::unavailable("payroll policy resolution is unavailable")
        })?;
    let required = matches!(resolved.get(&keys[0]), Some(Ok(v)) if matches!(v.value, SettingValue::Bool(true)));
    let format = match resolved.get(&keys[1]) {
        Some(Ok(v)) => match &v.value {
            SettingValue::Code(code) => *code,
            _ => {
                return Err(RestError::unavailable(
                    "bank transfer format did not resolve",
                ));
            }
        },
        _ => {
            return Err(RestError::unavailable(
                "bank transfer format did not resolve",
            ));
        }
    };
    Ok((required, format))
}

/// Leave out each transfer whose person has no account on file, or an unconfirmed one where
/// confirmation is required; mark the rest with their bank and last four digits.
async fn apply_accounts(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    batch: &mut BankTransferBatch,
    required: bool,
) -> Result<(), RestError> {
    let ids: Vec<Uuid> = batch.items.iter().filter_map(|i| i.employee_id).collect();
    let accounts = masked_for(tx, *org.as_uuid(), &ids)
        .await
        .map_err(|e| RestError::new(e.status, e.code, e.message))?;
    let mut kept = Vec::with_capacity(batch.items.len());
    for mut item in std::mem::take(&mut batch.items) {
        let account = item.employee_id.and_then(|id| accounts.get(&id));
        let reason = match account {
            None => Some("MISSING_BANK_ACCOUNT"),
            Some(a) if required && a.confirmed_at.is_none() => Some("UNCONFIRMED_BANK_ACCOUNT"),
            Some(_) => None,
        };
        if let Some(reason) = reason {
            batch.excluded.push(BankTransferExclusion {
                line_id: item.line_id,
                employee_id: item.employee_id,
                employee_name: item.employee_name,
                reason,
                net_pay_won: Some(item.net_pay_won),
            });
            continue;
        }
        if let Some(a) = account {
            item.bank_name = Some(a.bank_name.clone());
            item.account_last4 = Some(a.account_last4.clone());
        }
        kept.push(item);
    }
    batch.items = kept;
    batch.transfer_count = batch.items.len();
    batch.excluded_count = batch.excluded.len();
    let total: i128 = batch.items.iter().map(|i| i128::from(i.net_pay_won)).sum();
    batch.total_transfer_won = i64::try_from(total).unwrap_or(i64::MAX);
    Ok(())
}

pub(crate) async fn bank_transfer_export(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Query(query): Query<ExportQuery>,
) -> Result<Response, RestError> {
    require_exports_toggle(&state)?;
    let principal = principal_from_headers(&state, &headers).await?;
    let format = query
        .format
        .as_deref()
        .unwrap_or("json")
        .trim()
        .to_ascii_lowercase();
    if !matches!(format.as_str(), "json" | "csv") {
        return Err(RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation",
            "format must be json or csv",
        ));
    }
    let purpose = parse_purpose(query.export_purpose)?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let vault: Option<Arc<dyn RrnVault>> = state.account_vault.clone();
    let payload = with_audits::<_, ExportPayload, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            require_pay_export_in_tx(tx, org, actor).await?;
            let mut batch = load_bank_transfer_batch_in_tx(tx, run_id)
                .await
                .map_err(RestError::from_lifecycle)?;
            let (required, layout) = transfer_policy(tx, org).await?;
            apply_accounts(tx, org, &mut batch, required).await?;
            let payload = if format == "csv" {
                // The file carries the numbers: the bank export grant on top of the pay grants.
                require_bank_export_in_tx(tx, org, actor).await?;
                if layout != "GENERIC_CSV" {
                    return Err(RestError::unavailable(
                        "this bank transfer file layout is not supported",
                    ));
                }
                let ids: Vec<Uuid> = batch.items.iter().filter_map(|i| i.employee_id).collect();
                let sealed = sealed_for(tx, *org.as_uuid(), &ids)
                    .await
                    .map_err(|e| RestError::new(e.status, e.code, e.message))?;
                let opened: HashMap<_, _> = open_all(vault.as_ref(), *org.as_uuid(), sealed)
                    .await
                    .map_err(|e| RestError::new(e.status, e.code, e.message))?
                    .into_iter()
                    .map(|a| (a.employee_id, a))
                    .collect();
                // The file pays exactly the transfers the preview and the audit count.
                if ids.iter().any(|id| !opened.contains_key(id)) {
                    return Err(RestError::new(
                        StatusCode::CONFLICT,
                        "bank_accounts_changed",
                        "a salary account changed while the file was written; download it again",
                    ));
                }
                ExportPayload {
                    bytes: bank_transfer_csv(&batch, &opened),
                    content_type: "text/csv; charset=utf-8",
                    filename: Some(format!(
                        "{}.csv",
                        batch.batch_reference.to_ascii_lowercase()
                    )),
                }
            } else {
                ExportPayload {
                    bytes: serde_json::to_vec(&batch).map_err(|err| {
                        RestError::new(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "internal",
                            format!("failed to serialize bank transfer batch: {err}"),
                        )
                    })?,
                    content_type: "application/json",
                    filename: None,
                }
            };
            // The JSON batch also names the excluded people; the CSV holds transfers only.
            let excluded = (format != "csv").then_some(&batch.excluded);
            let subject_employee_ids: Vec<Uuid> = batch
                .items
                .iter()
                .filter_map(|i| i.employee_id)
                .chain(excluded.into_iter().flatten().filter_map(|e| e.employee_id))
                .collect();
            let subject_line_ids: Vec<Uuid> = batch
                .items
                .iter()
                .map(|i| i.line_id)
                .chain(excluded.into_iter().flatten().map(|e| e.line_id))
                .collect();
            let event = audit_event(
                actor,
                org,
                "payroll_run.bank_transfer.export",
                "payroll_draft_run",
                run_id,
                Some(json!({
                    "format": format,
                    "export_purpose": purpose,
                    "row_count": batch.transfer_count,
                    "transfer_count": batch.transfer_count,
                    "excluded_count": batch.excluded_count,
                    "total_transfer_won": batch.total_transfer_won,
                    "subject_employee_ids": subject_employee_ids,
                    "subject_line_ids": subject_line_ids,
                    "payload_sha256": sha256_hex(&payload.bytes),
                })),
            )?;
            Ok((payload, vec![event]))
        })
    })
    .await?;
    Ok(build_response(payload))
}
