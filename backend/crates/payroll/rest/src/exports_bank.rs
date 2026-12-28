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
    BankTransferBatch, hold_for_bank_file_in_tx, load_bank_transfer_batch_in_tx,
    record_bank_transfer_file_in_tx, same_transfer, sha256_hex,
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

/// Whether `actor` holds the tenant's Bank grant at `level`.
async fn bank_level_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    level: Level,
) -> Result<bool, RestError> {
    let facts = load_facts(tx, org, *actor.as_uuid())
        .await
        .map_err(RestError::from_kernel)?;
    let tenant = NodeRef {
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    };
    facts
        .authorize(&action_group(Domain::Bank, level), tenant)
        .map_err(|e| RestError::unavailable(format!("bank grant decision unavailable: {e}")))
}

/// The file holds account numbers: the tenant's `bank:export` on top of the pay grants. The
/// preview needs the pay grants, and shows where each transfer goes only to a Bank holder.
async fn require_bank_export_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
) -> Result<(), RestError> {
    if bank_level_in_tx(tx, org, actor, Level::Export).await? {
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

fn conflict(code: &'static str, message: &'static str) -> RestError {
    RestError::new(StatusCode::CONFLICT, code, message)
}

/// What the audit keeps of a file: a digest of each line, its net and the last four digits it
/// pays, never of the numbers, which a digest would let anyone with the audit recover.
fn transfer_digest(batch: &BankTransferBatch) -> String {
    let mut lines: Vec<_> = batch
        .items
        .iter()
        .map(|i| (i.line_id, i.net_pay_won, i.account_last4.as_deref()))
        .collect();
    lines.sort_unstable();
    let lines: Vec<_> = lines
        .into_iter()
        .map(|(line_id, net, last4)| json!({ "line_id": line_id, "net_pay_won": net, "account_last4": last4 }))
        .collect();
    sha256_hex(serde_json::Value::Array(lines).to_string().as_bytes())
}

/// Which file a download is: the file for the bank, recorded for its submission, or a marked copy
/// of the file already with it. A copy needs a file submitted and is that file; a second file
/// while one is with the bank could pay twice; a file differing from one already downloaded
/// replaces it only when asked.
async fn settle_file_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    batch: &BankTransferBatch,
    duplicate: bool,
    replace: bool,
) -> Result<(), RestError> {
    let submitted: Option<(bool, Option<serde_json::Value>)> = sqlx::query_as(
        "SELECT status IN ('SUBMITTED_TO_BANK', 'PAID'), submitted_transfer \
           FROM payroll_disbursements WHERE run_id = $1",
    )
    .bind(batch.run_id)
    .fetch_optional(tx.as_mut())
    .await
    .map_err(console_platform_db::DbError::from)?;
    match (submitted, duplicate) {
        (Some((true, _)), false) => Err(conflict(
            "bank_transfer_already_submitted",
            "this run's bank file was submitted to the bank; download a marked copy for reference",
        )),
        (Some((true, file)), true) => match file {
            Some(file) if !same_transfer(&file, &batch.transfer_record()) => Err(conflict(
                "bank_transfer_copy_changed",
                "the file submitted to the bank can no longer be written again: a net or an \
                 account it paid has changed since",
            )),
            _ => Ok(()),
        },
        (_, true) => Err(conflict(
            "bank_transfer_not_submitted",
            "no bank file of this run was submitted to the bank, so there is no copy to mark",
        )),
        (_, false) => record_bank_transfer_file_in_tx(tx, batch, replace)
            .await
            .map_err(RestError::from_lifecycle),
    }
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
    if !matches!(format.as_str(), "json" | "csv" | "xlsx") {
        return Err(RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation",
            "format must be json, csv or xlsx",
        ));
    }
    let duplicate = query.duplicate.unwrap_or(false);
    let replace = query.replace.unwrap_or(false);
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
            let file = format != "json";
            if file {
                // The file carries the numbers: the bank export grant on top of the pay grants.
                require_bank_export_in_tx(tx, org, actor).await?;
                hold_for_bank_file_in_tx(tx, run_id)
                    .await
                    .map_err(RestError::from_lifecycle)?;
            }
            let mut batch = load_bank_transfer_batch_in_tx(tx, run_id)
                .await
                .map_err(RestError::from_lifecycle)?;
            if !file && !bank_level_in_tx(tx, org, actor, Level::View).await? {
                for item in &mut batch.items {
                    (item.bank_name, item.account_last4) = (None, None);
                    (item.bank_code, item.doubt) = (None, None);
                }
            }
            let layout = transfer_layout(tx, org).await?;
            let payload = if file {
                if layout != "GENERIC_CSV" {
                    return Err(RestError::unavailable(
                        "this bank transfer file layout is not supported",
                    ));
                }
                settle_file_in_tx(tx, &batch, duplicate, replace).await?;
                if duplicate {
                    batch.batch_reference.push_str("-DUP");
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
                // The file pays exactly the transfers, and the accounts, the batch and the audit name.
                let changed = batch.items.iter().any(|item| {
                    item.employee_id
                        .and_then(|id| opened.get(&id))
                        .map(|account| account.number.last4())
                        != item.account_last4.as_deref()
                });
                if changed {
                    return Err(conflict(
                        "bank_accounts_changed",
                        "a salary account changed while the file was written; download it again",
                    ));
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
                    "replace": replace,
                    "export_purpose": purpose,
                    "row_count": batch.transfer_count,
                    "transfer_count": batch.transfer_count,
                    "excluded_count": batch.excluded_count,
                    "total_transfer_won": batch.total_transfer_won,
                    "subject_employee_ids": subject_employee_ids,
                    "subject_line_ids": subject_line_ids,
                    "transfer_sha256": transfer_digest(&batch),
                })),
            )?;
            Ok((payload, vec![event]))
        })
    })
    .await?;
    Ok(build_response(payload))
}
