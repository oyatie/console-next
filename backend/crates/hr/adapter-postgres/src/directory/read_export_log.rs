// SPDX-License-Identifier: LicenseRef-Proprietary
//! What every download of personal data states and leaves behind: its purpose, its row in the export log, and
//! the access log line of one that was refused.

use console_kernel_core::BranchScope;
use console_platform_authz::Principal;
use console_platform_db::with_audits;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::HrError;
use crate::authz::HrReach;
use crate::clock::today_kst;
use crate::directory::access_log::{DirectoryAccess, access_event};

/// The download purpose codes (governance design S6).
// a fixed list until GOV-RC-1 ships the `export_purpose` reason
// domain; then validate against that domain instead.
pub const EXPORT_PURPOSES: &[&str] = &[
    "AUTHORITY_SUBMISSION",
    "AUDIT_RESPONSE",
    "INTERNAL_REVIEW",
    "DISPUTE_RESPONSE",
    "DATA_SUBJECT_REQUEST",
    "OTHER",
];

/// 422 `export_purpose_required`: no purpose, or one outside [`EXPORT_PURPOSES`].
pub fn export_purpose_required() -> HrError {
    HrError {
        errors: None,
        status: StatusCode::UNPROCESSABLE_ENTITY,
        code: "export_purpose_required",
        message: "export_purpose is required: AUTHORITY_SUBMISSION, AUDIT_RESPONSE, \
                  INTERNAL_REVIEW, DISPUTE_RESPONSE, DATA_SUBJECT_REQUEST or OTHER"
            .to_owned(),
        refusals: None,
    }
}

/// `excel_export_logs.scope_key` as the reporting exports write it.
/// The export log's scope column: `ALL`, or the reach's nodes and branches.
pub(crate) fn scope_key(reach: &HrReach) -> String {
    let HrReach::Within { scope, branches } = reach else {
        return "ALL".to_owned();
    };
    let mut parts = Vec::new();
    let tagged = |tag: &str, ids: &[uuid::Uuid]| {
        ids.iter()
            .map(|id| format!("{tag}:{id}"))
            .collect::<Vec<_>>()
    };
    parts.extend(tagged("LE", &scope.entities));
    parts.extend(tagged("WP", &scope.workplaces));
    parts.extend(tagged("DEPT", &scope.units));
    if let Some(BranchScope::Branches(set)) = branches {
        parts.extend(set.iter().map(ToString::to_string));
    }
    parts.join(",")
}

/// The stated download purpose, or 422 `export_purpose_required` with the
/// refusal itself recorded, its details naming what was asked for (`view`).
pub(crate) async fn admitted_purpose(
    pool: &PgPool,
    principal: &Principal,
    given: Option<&str>,
    mut view: Value,
) -> Result<&'static str, HrError> {
    let given = given.map(str::trim);
    if let Some(purpose) = given.and_then(|given| EXPORT_PURPOSES.iter().find(|p| **p == given)) {
        return Ok(purpose);
    }
    view["code"] = json!("export_purpose_required");
    view["export_purpose_given"] = json!(given.is_some());
    log_refusal(pool, principal, view).await?;
    Err(export_purpose_required())
}

/// The access log event of a download that was not given, in a transaction of its own.
pub(crate) async fn log_refusal(
    pool: &PgPool,
    principal: &Principal,
    view: Value,
) -> Result<(), HrError> {
    let access = match view["view"].as_str() {
        Some("employee_records") => DirectoryAccess::RecordDownloadRefused,
        _ => DirectoryAccess::DownloadRefused,
    };
    let refused = access_event(principal, access, &[], None, view)?;
    with_audits::<_, _, HrError>(pool, principal.org_id, move |_tx| {
        Box::pin(async move { Ok(((), vec![refused])) })
    })
    .await
}

/// The `excel_export_logs` row of one download of `rows` rows; its id.
pub(crate) async fn log_export(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    kind: &str,
    scope_key: &str,
    file_name: &str,
    rows: usize,
    purpose: &str,
) -> Result<Uuid, HrError> {
    let log_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO excel_export_logs (id, org_id, actor, scope_key, export_kind, \
         export_date, file_name, source_notes, export_purpose) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(log_id)
    .bind(*principal.org_id.as_uuid())
    .bind(*principal.user_id.as_uuid())
    .bind(scope_key)
    .bind(kind)
    .bind(today_kst())
    .bind(file_name)
    .bind(json!([{ "row_count": rows }]))
    .bind(purpose)
    .execute(tx.as_mut())
    .await?;
    Ok(log_id)
}
