// SPDX-License-Identifier: LicenseRef-Proprietary
//! Accepting a bulk personnel order as a job: the request's own checks, then its job row under the
//! Idempotency-Key.

use console_platform_authz::Principal;
use console_platform_db::with_audits;
use serde_json::Value;
use sqlx::Row;

use super::{BulkLifecycleJob, JOB_COLUMNS, job_from_row, progress_audit};
use crate::authz::HrReach;
use crate::idempotency::idempotency_key_reused;
use crate::lifecycle::bulk_selection::resolve_selection_in;
use crate::lifecycle::requests::BulkEmployeeLifecycleEventRequest;
use crate::lifecycle::{action_refusals, bulk_plan::bulk_input, normalize::setup_note};
use crate::{HrError, HrService};

impl HrService {
    /// Accepts a bulk personnel order as a job: the request's own checks
    /// refuse at once (422, nothing written); the job row is the
    /// Idempotency-Key's, so the same key and body answer the same job
    /// (`false`: nothing to drive) and another body is 409
    /// `idempotency_key_reused`.
    pub async fn accept_bulk_lifecycle_job(
        &self,
        principal: &Principal,
        idempotency_key: String,
        request: Value,
    ) -> Result<(BulkLifecycleJob, bool), HrError> {
        let body: BulkEmployeeLifecycleEventRequest = serde_json::from_value(request.clone())
            .map_err(|_| HrError::validation("bulk request is not readable"))?;
        let (org, actor, principal) = (principal.org_id, principal.user_id, principal.clone());
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                action_refusals::require_bulk_permission(tx, &principal).await?;
                let mut input = bulk_input(body)?;
                setup_note(tx, *org.as_uuid(), &mut input.transition).await?;
                let text = request.to_string();
                let inserted = sqlx::query(sqlx::AssertSqlSafe(format!(
                    "INSERT INTO employee_lifecycle_bulk_jobs \
                       (org_id, idempotency_key, request_fingerprint, request, requested_by) \
                     VALUES ($1, $2, encode(sha256(convert_to($3, 'UTF8')), 'hex'), $3::jsonb, $4) \
                     ON CONFLICT (org_id, idempotency_key) DO NOTHING RETURNING {JOB_COLUMNS}"
                )))
                .bind(*org.as_uuid())
                .bind(&idempotency_key)
                .bind(&text)
                .bind(*actor.as_uuid())
                .fetch_optional(tx.as_mut())
                .await?;
                if let Some(row) = inserted {
                    // A selection that no longer matches what the caller confirmed is refused here, so the
                    // refusal rolls the new job back instead of leaving a job that can only fail.
                    if let Some(selection) = &input.selection {
                        let reach = HrReach::from(&principal.branch_scope);
                        resolve_selection_in(tx, selection, reach, Some(&principal)).await?;
                    }
                    let job = job_from_row(&row)?;
                    let audit = progress_audit(org, actor, &job)?;
                    return Ok(((job, true), vec![audit]));
                }
                let row = sqlx::query(sqlx::AssertSqlSafe(format!(
                    "SELECT {JOB_COLUMNS}, request_fingerprint = \
                       encode(sha256(convert_to($3, 'UTF8')), 'hex') AS same \
                     FROM employee_lifecycle_bulk_jobs WHERE org_id = $1 AND idempotency_key = $2"
                )))
                .bind(*org.as_uuid())
                .bind(&idempotency_key)
                .bind(&text)
                .fetch_one(tx.as_mut())
                .await?;
                if !row.try_get::<bool, _>("same")? {
                    return Err(idempotency_key_reused());
                }
                Ok(((job_from_row(&row)?, false), Vec::new()))
            })
        })
        .await
    }
}
