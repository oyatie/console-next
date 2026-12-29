// SPDX-License-Identifier: LicenseRef-Proprietary
//! A bulk job's driver: one batch per transaction.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use console_kernel_core::{AuditEvent, OrgId};
use console_platform_authz::Principal;
use console_platform_db::with_audits;
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::act::{apply_batch, open_batch};
use super::resume::next_size;
use super::{
    BulkAct, EmployeeBulkJob, FORGET, JOB_COLUMNS, authority, batch_event, job_from_row,
    progress_event,
};
use crate::{HrError, HrService};

/// What one step of a driver found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulkJobStep {
    /// No job of the act is queued or running.
    Idle,
    /// Another driver is in a batch of the act.
    Busy,
    /// The batch could not start yet (an import holds the tenant); the job stays running and is driven again later.
    Waiting,
    /// A batch was applied, or a job started or ended.
    Progressed,
}

/// Batch refusals that pass: the job waits for them rather than ending, until it has had no batch for 30 minutes.
const PASSING: [&str; 2] = ["import_applying", "import_rollback_queued"];
const WAIT_EXPIRED: &str = "heartbeat_at < now() - interval '30 minutes' AS wait_expired";

impl HrService {
    /// Runs batches of the tenant's jobs of `act`, oldest job first, until none is left, another driver holds
    /// them, or one waits. Returns the steps taken.
    pub async fn drive_bulk_jobs(&self, org: OrgId, act: BulkAct) -> usize {
        let mut steps = 0;
        let mut size = act.batch_size();
        loop {
            let claimed = Arc::new(Mutex::new(None));
            let started = Instant::now();
            match self
                .step_claiming(org, act, size, Arc::clone(&claimed))
                .await
            {
                Ok(BulkJobStep::Progressed) => {
                    steps += 1;
                    size = next_size(act, size, started.elapsed());
                }
                Ok(_) => return steps,
                Err(error) => {
                    // The batch rolled back whole; the schedule loop drives the job again a minute later.
                    tracing::warn!(org = %org, act = act.code(), code = error.code, "bulk job batch stopped");
                    let job = claimed.lock().ok().and_then(|job| *job);
                    if let Err(error) = self.count_failed_step(org, act, job).await {
                        tracing::warn!(org = %org, code = error.code, "a failed bulk job step was not counted");
                    }
                    return steps;
                }
            }
        }
    }

    /// One transaction of the driver: starts the oldest queued job when none runs, ends a job asked to stop or
    /// whose submitter's authority changed, or applies the act to the next batch of its people and records each
    /// outcome beside the change.
    ///
    /// # Errors
    /// A failure outside any one person (the batch rolls back whole).
    pub async fn bulk_job_step(&self, org: OrgId, act: BulkAct) -> Result<BulkJobStep, HrError> {
        self.step_claiming(org, act, act.batch_size(), Arc::new(Mutex::new(None)))
            .await
    }

    /// A step that leaves the id of the job it claimed in `claimed`, so a failure is counted against that job.
    pub(super) async fn step_claiming(
        &self,
        org: OrgId,
        act: BulkAct,
        size: usize,
        claimed: Arc<Mutex<Option<Uuid>>>,
    ) -> Result<BulkJobStep, HrError> {
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move { step(tx, org, (act, size), &claimed).await })
        })
        .await
    }
}

pub(super) type Stepped = (BulkJobStep, Vec<AuditEvent>);

async fn step(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    (act, size): (BulkAct, usize),
    claimed: &Mutex<Option<Uuid>>,
) -> Result<Stepped, HrError> {
    let org_uuid = *org.as_uuid();
    // One driver per tenant and act: a second one returns at once and the first goes on.
    let mine: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("employee_bulk_job:{org_uuid}:{}", act.code()))
            .fetch_one(tx.as_mut())
            .await?;
    if !mine {
        return Ok((BulkJobStep::Busy, Vec::new()));
    }
    let running = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {JOB_COLUMNS}, principal, authority, failed_steps, params, {WAIT_EXPIRED} FROM employee_bulk_jobs \
          WHERE org_id = $1 AND act = $2 AND state IN ('running', 'stopping') FOR UPDATE"
    )))
    .bind(org_uuid)
    .bind(act.code())
    .fetch_optional(tx.as_mut())
    .await?;
    let promoted = running.is_none();
    let row = match running {
        Some(row) => row,
        None => {
            let started = sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE employee_bulk_jobs SET state = 'running', started_at = now(), heartbeat_at = now() \
                  WHERE org_id = $1 AND id = (SELECT id FROM employee_bulk_jobs \
                    WHERE org_id = $1 AND act = $2 AND state = 'queued' \
                    ORDER BY created_at, id LIMIT 1 FOR UPDATE) \
                 RETURNING {JOB_COLUMNS}, principal, authority, failed_steps, params, {WAIT_EXPIRED}"
            )))
            .bind(org_uuid)
            .bind(act.code())
            .fetch_optional(tx.as_mut())
            .await?;
            match started {
                Some(row) => row,
                None => return Ok((BulkJobStep::Idle, Vec::new())),
            }
        }
    };
    let job = job_from_row(&row)?;
    // A step that failed (a batch past its timeout among the causes) is retried at half the size per failure.
    let failed_steps: i32 = row.try_get("failed_steps")?;
    let size = size.min((act.batch_size() >> failed_steps.clamp(0, 16)).max(1));
    if let Ok(mut held) = claimed.lock() {
        *held = Some(job.id);
    }
    if job.state == "stopping" {
        return end(tx, act, org, job.id, "stopped", None).await;
    }
    if authority(tx, org_uuid, job.requested_by).await? != row.try_get::<String, _>("authority")? {
        let error = json!({
            "code": "bulk_job_authority_changed",
            "message": "the submitter's account or sessions changed while the job ran; the people not reached were left as they were",
        });
        return end(tx, act, org, job.id, "failed", Some(error)).await;
    }
    let Ok(principal) = serde_json::from_value::<Principal>(row.try_get::<Value, _>("principal")?)
    else {
        let error = json!({
            "code": "bulk_job_principal_unreadable",
            "message": "this server cannot read who the job acts for; the people not reached were left as they were",
        });
        return end(tx, act, org, job.id, "failed", Some(error)).await;
    };
    let params: Value = row.try_get("params")?;
    sqlx::query("SAVEPOINT bulk_job_batch")
        .execute(tx.as_mut())
        .await?;
    match open_batch(act, tx, &principal, &params).await {
        Ok(()) => {}
        Err(error) if error.status.is_client_error() => {
            sqlx::query("ROLLBACK TO SAVEPOINT bulk_job_batch")
                .execute(tx.as_mut())
                .await?;
            if PASSING.contains(&error.code) && row.try_get::<bool, _>("wait_expired")? {
                let error = json!({
                    "code": "bulk_job_wait_expired",
                    "message": "an import held the tenant for 30 minutes; the people not reached were left as they were",
                });
                return end(tx, act, org, job.id, "failed", Some(error)).await;
            }
            if PASSING.contains(&error.code) {
                // Started now: the screen learns it runs, though its first batch waits.
                let events = if promoted {
                    vec![progress_event(org, &job)?]
                } else {
                    Vec::new()
                };
                return Ok((BulkJobStep::Waiting, events));
            }
            let error = json!({"code": error.code, "message": error.message});
            return end(tx, act, org, job.id, "failed", Some(error)).await;
        }
        Err(error) => return Err(error),
    }
    sqlx::query("RELEASE SAVEPOINT bulk_job_batch")
        .execute(tx.as_mut())
        .await?;
    // People the server failed on before go after the rest, and only once their wait has passed (longer after each
    // failure), so a passing trouble has time to pass.
    let people: Vec<(Uuid, i32)> = sqlx::query_as(concat!(
        "SELECT employee_id, attempts FROM employee_bulk_job_items \
          WHERE org_id = $1 AND job_id = $2 AND state = 'pending' \
            AND (tried_at IS NULL OR tried_at < now() - make_interval(secs => 30 * attempts)) \
          ORDER BY attempts, ",
        crate::registration_void::merged_into!("employee_id"),
        ", employee_id LIMIT $3 FOR UPDATE SKIP LOCKED",
    ))
    .bind(org_uuid)
    .bind(job.id)
    .bind(i64::try_from(size).unwrap_or(i64::MAX))
    .fetch_all(tx.as_mut())
    .await?;
    if people.is_empty() && job.pending > 0 {
        // Only people waiting out a retry are left: the schedule loop's stale pass drives the job again.
        let events = if promoted {
            vec![progress_event(org, &job)?]
        } else {
            Vec::new()
        };
        return Ok((BulkJobStep::Waiting, events));
    }
    if people.is_empty() {
        return end(tx, act, org, job.id, "done", None).await;
    }
    let (outcomes, mut events) = apply_batch(act, tx, (&principal, &params), people).await?;
    sqlx::query(
        "UPDATE employee_bulk_job_items i \
            SET state = o.state, code = o.code, message = left(o.message, 500), \
                processed_at = CASE WHEN o.state = 'pending' THEN NULL ELSE now() END, \
                tried_at = CASE WHEN o.state = 'pending' THEN now() END, \
                attempts = i.attempts + CASE WHEN o.state IN ('pending', 'failed') THEN 1 ELSE 0 END \
           FROM unnest($3::uuid[], $4::text[], $5::text[], $6::text[]) AS o(employee_id, state, code, message) \
          WHERE i.org_id = $1 AND i.job_id = $2 AND i.employee_id = o.employee_id",
    )
    .bind(org_uuid)
    .bind(job.id)
    .bind(&outcomes.ids)
    .bind(&outcomes.states)
    .bind(&outcomes.codes)
    .bind(&outcomes.messages)
    .execute(tx.as_mut())
    .await?;
    let counted = sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE employee_bulk_jobs SET done = done + $3, refused = refused + $4, failed = failed + $5, \
           failed_steps = 0, heartbeat_at = now() WHERE org_id = $1 AND id = $2 RETURNING {JOB_COLUMNS}"
    )))
    .bind(org_uuid)
    .bind(job.id)
    .bind(outcomes.count("done"))
    .bind(outcomes.count("refused"))
    .bind(outcomes.count("failed"))
    .fetch_one(tx.as_mut())
    .await?;
    let job = job_from_row(&counted)?;
    if job.pending == 0 {
        let (stepped, ended) = end(tx, act, org, job.id, "done", None).await?;
        events.extend(ended);
        return Ok((stepped, events));
    }
    events.push(progress_event(org, &job)?);
    Ok((BulkJobStep::Progressed, events))
}

/// Ends the job in `state` (the people not reached stay pending), with its progress event and the act's one batch
/// event over the whole job. An ended job keeps its counts and outcome, not what it applied (a note about the
/// people) or the grants it acted with.
pub(super) async fn end(
    tx: &mut Transaction<'_, Postgres>,
    act: BulkAct,
    org: OrgId,
    id: Uuid,
    state: &str,
    error: Option<Value>,
) -> Result<Stepped, HrError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE employee_bulk_jobs SET state = $3, error = $4, finished_at = now(), heartbeat_at = now(), \
           {FORGET} WHERE org_id = $1 AND id = $2 RETURNING {JOB_COLUMNS}"
    )))
    .bind(org.as_uuid())
    .bind(id)
    .bind(state)
    .bind(error)
    .fetch_one(tx.as_mut())
    .await?;
    let job: EmployeeBulkJob = job_from_row(&row)?;
    let events = vec![progress_event(org, &job)?, batch_event(act, org, &job)?];
    Ok((BulkJobStep::Progressed, events))
}
