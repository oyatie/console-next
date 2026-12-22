// SPDX-License-Identifier: LicenseRef-Proprietary
//! The bank transfer file of an approved run. The preview (JSON) shows each transfer's bank and
//! last four digits; the file (CSV) carries the account numbers, opened from the sealed store only
//! while it is written and audited with it. A person with no account on file, or with one the
//! employee has not confirmed where the tenant requires that, is left out with the reason.
use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use console_hr_adapter_postgres::bank_account::transfer::{TenantVault, open_all, sealed_for};
use console_kernel_core::{KernelError, OrgId, UserId};
use console_payroll_adapter_postgres::exports::{
    load_bank_transfer_batch_in_tx, record_bank_transfer_file_in_tx, sha256_hex,
};
use console_platform_authz::Feature;
use console_platform_authz::access::{Domain, Level, NodeKind, NodeRef, action_group};
use console_platform_authz::cedar_pbac::visible::load_facts;
use console_platform_db::{with_audits, with_org_conn};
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
use crate::exports_format::{bank_transfer_csv, bank_transfer_xlsx};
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

/// The tenant's bank transfer file layout. Who is paid is the batch's decision.
async fn transfer_layout(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
) -> Result<&'static str, RestError> {
    let now: OffsetDateTime = sqlx::query_scalar("SELECT now()")
        .fetch_one(tx.as_mut())
        .await
        .map_err(console_platform_db::DbError::from)?;
    let keys = [SettingKey::PayrollBankTransferFormat];
    let resolved = resolve_in_tx(tx.as_mut(), org, &keys, None, now)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "bank transfer policy resolution failed");
            RestError::unavailable("payroll policy resolution is unavailable")
        })?;
    let format = match resolved.get(&keys[0]) {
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
    Ok(format)
}

const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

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
    if !matches!(format.as_str(), "json" | "csv" | "xlsx") {
        return Err(RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation",
            "format must be json, csv or xlsx",
        ));
    }
    let duplicate = query.duplicate.unwrap_or(false);
    let purpose = parse_purpose(query.export_purpose)?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    // The file's numbers open with the tenant's keys, resolved before the transaction opens and
    // only for a holder of the bank export grant: resolving may provision the tenant's data key.
    // The grant is checked again inside the transaction, which stays the authority.
    let vault = match format.as_str() {
        "json" => None,
        _ => {
            with_org_conn::<_, _, RestError>(&pool, org, move |tx| {
                Box::pin(async move { require_bank_export_in_tx(tx, org, actor).await })
            })
            .await?;
            TenantVault::resolve(state.account_vault.as_ref(), *org.as_uuid()).await
        }
    };
    let payload = with_audits::<_, ExportPayload, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            require_pay_export_in_tx(tx, org, actor).await?;
            let batch = load_bank_transfer_batch_in_tx(tx, run_id)
                .await
                .map_err(RestError::from_lifecycle)?;
            let layout = transfer_layout(tx, org).await?;
            let payload = if format != "json" {
                // The file carries the numbers: the bank export grant on top of the pay grants.
                require_bank_export_in_tx(tx, org, actor).await?;
                // A file already with the bank is not issued again: a second could pay twice.
                let submitted: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM payroll_disbursements WHERE run_id = $1 \
                       AND status IN ('SUBMITTED_TO_BANK', 'PAID'))",
                )
                .bind(run_id)
                .fetch_one(tx.as_mut())
                .await
                .map_err(console_platform_db::DbError::from)?;
                if submitted && !duplicate {
                    return Err(RestError::new(
                        StatusCode::CONFLICT,
                        "bank_transfer_already_submitted",
                        "this run's bank file was submitted to the bank; download a duplicate for reference",
                    ));
                }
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
                // The file downloaded is the one that goes to the bank: its submission attests it.
                // A duplicate is a reference copy and leaves the recorded file alone.
                if !duplicate {
                    record_bank_transfer_file_in_tx(tx, &batch)
                        .await
                        .map_err(RestError::from_lifecycle)?;
                }
                let (bytes, content_type) = if format == "xlsx" {
                    let bytes = bank_transfer_xlsx(&batch, &opened).map_err(|err| {
                        RestError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", err)
                    })?;
                    (bytes, XLSX)
                } else {
                    (
                        bank_transfer_csv(&batch, &opened),
                        "text/csv; charset=utf-8",
                    )
                };
                ExportPayload {
                    bytes,
                    content_type,
                    filename: Some(format!(
                        "{}.{format}",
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
            let excluded = (format == "json").then_some(&batch.excluded);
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
                    "duplicate": duplicate,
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
