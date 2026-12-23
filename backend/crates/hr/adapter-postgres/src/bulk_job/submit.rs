// SPDX-License-Identifier: LicenseRef-Proprietary
//! A job's submit: the people it names, resolved and frozen, and the job row under the request's Idempotency-Key.

use std::collections::BTreeSet;

use console_kernel_core::AuditEvent;
use console_platform_authz::{Feature, Principal};
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::{
    BulkAct, EmployeeBulkJob, JOB_COLUMNS, MAX_JOB_ITEMS, authority, job_from_row, progress_event,
};
use crate::HrError;
use crate::authz::{Tier, hr_reach_in};
use crate::directory::create_guard::registration_key_reused as idempotency_key_reused;
use crate::lifecycle::bulk_selection::{BulkSelection, resolve_selection_in};

/// The job an earlier submit of this user under `key` made: the same act and body answer it (nothing new is written), another body
/// is 409 `idempotency_key_reused`. Read before anything is resolved, so a replay keeps the people it froze.
///
/// # Errors
/// `idempotency_key_reused`, or the read.
pub(crate) async fn replay(
    tx: &mut Transaction<'_, Postgres>,
    (org, user): (Uuid, Uuid),
    key: &str,
    fingerprint: &str,
) -> Result<Option<EmployeeBulkJob>, HrError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {JOB_COLUMNS}, request_fingerprint = encode(sha256(convert_to($3, 'UTF8')), 'hex') AS same \
           FROM employee_bulk_jobs WHERE org_id = $1 AND idempotency_key = $2 AND requested_by = $4"
    )))
    .bind(org)
    .bind(key)
    .bind(fingerprint)
    .bind(user)
    .fetch_optional(tx.as_mut())
    .await?;
    match row {
        None => Ok(None),
        Some(row) if row.try_get::<bool, _>("same")? => Ok(Some(job_from_row(&row)?)),
        Some(_) => Err(idempotency_key_reused()),
    }
}

/// The people a submit names, in id order: its distinct ids, or its selection (the roster's filter minus exclusions)
/// resolved under the caller's branch scope and bound to the count the caller confirmed (409
/// `bulk_selection_changed` otherwise). Exactly one of the two, naming 1 to [`MAX_JOB_ITEMS`] people.
///
/// # Errors
/// 422 for neither, both, or a count out of range; 409 `bulk_selection_changed`.
pub async fn resolve_targets(
    tx: &mut Transaction<'_, Postgres>,
    (principal, feature, tier): (&Principal, Feature, Tier),
    employee_ids: &[Uuid],
    selection: Option<&BulkSelection>,
) -> Result<Vec<Uuid>, HrError> {
    let out_of_range =
        || HrError::validation(format!("a bulk job names 1 to {MAX_JOB_ITEMS} people"));
    match (employee_ids.is_empty(), selection) {
        (false, None) => {
            // Sorted, so people are locked in one order whoever asks; a repeated id is one person.
            let ids: Vec<Uuid> = employee_ids
                .iter()
                .copied()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            if ids.len() > MAX_JOB_ITEMS {
                return Err(out_of_range());
            }
            Ok(ids)
        }
        (true, Some(selection)) => {
            if selection.expected_count == 0 || selection.expected_count > MAX_JOB_ITEMS {
                return Err(out_of_range());
            }
            let reach = hr_reach_in(principal, feature, tier)?;
            resolve_selection_in(tx, selection, reach, Some(principal)).await
        }
        _ => Err(HrError::validation(
            "name the people with exactly one of their ids or a selection",
        )),
    }
}

/// Writes the queued job and its items (or answers the job a concurrent submit under the same key wrote first).
/// Returns the job, whether this call created it, and its first progress event.
///
/// # Errors
/// `idempotency_key_reused` when a concurrent submit under the key carried another body.
pub(crate) async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    act: BulkAct,
    (key, fingerprint): (&str, &str),
    params: Value,
    ids: &[Uuid],
) -> Result<(EmployeeBulkJob, bool, Vec<AuditEvent>), HrError> {
    let org = *principal.org_id.as_uuid();
    let user = *principal.user_id.as_uuid();
    let stored = serde_json::to_value(principal)
        .map_err(|_| HrError::internal("the bulk job's principal could not be stored"))?;
    let versions = authority(tx, org, user).await?;
    let total = i32::try_from(ids.len()).map_err(|_| HrError::validation("too many people"))?;
    let inserted = sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO employee_bulk_jobs (org_id, act, idempotency_key, request_fingerprint, params, requested_by, \
           principal, authority, total) \
         VALUES ($1, $2, $3, encode(sha256(convert_to($4, 'UTF8')), 'hex'), $5, $6, $7, $8, $9) \
         ON CONFLICT (org_id, requested_by, idempotency_key) DO NOTHING RETURNING {JOB_COLUMNS}"
    )))
    .bind(org)
    .bind(act.code())
    .bind(key)
    .bind(fingerprint)
    .bind(&params)
    .bind(user)
    .bind(&stored)
    .bind(&versions)
    .bind(total)
    .fetch_optional(tx.as_mut())
    .await?;
    let Some(row) = inserted else {
        let job = replay(tx, (org, user), key, fingerprint)
            .await?
            .ok_or_else(|| HrError::internal("the bulk job under this key is gone"))?;
        return Ok((job, false, Vec::new()));
    };
    let job = job_from_row(&row)?;
    sqlx::query(
        "INSERT INTO employee_bulk_job_items (org_id, job_id, employee_id) SELECT $1, $2, unnest($3::uuid[])",
    )
    .bind(org)
    .bind(job.id)
    .bind(ids)
    .execute(tx.as_mut())
    .await?;
    let event = progress_event(principal.org_id, &job)?;
    Ok((job, true, vec![event]))
}
