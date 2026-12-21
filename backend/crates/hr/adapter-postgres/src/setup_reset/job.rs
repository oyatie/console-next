// SPDX-License-Identifier: LicenseRef-Proprietary
//! The start-over job: one transaction that rolls back, unlinks, deletes and voids, its progress
//! written beside it, and the worker tick's resume of a job a restart interrupted.

use console_entity_adapter_postgres::setup_removal::void_structure_in_tx;
use console_kernel_core::{AuditAction, AuditEvent, OrgId, TraceContext};
use console_platform_authz::Principal;
use console_platform_db::{with_audits, with_org_conn};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{SetupResetCounts, counts_changed, counts_in_tx, not_setup};
use crate::import::apply_job::DriverSlot;
use crate::lifecycle::close_plan::types::entity_error;
use crate::registration_void::{SETUP_DELETE, setup_delete_in_tx};
use crate::{HrError, HrService};

impl HrService {
    /// Drives the job in the background, holding `slot` until it ends; the handle ends with it.
    pub fn spawn_setup_reset(
        self,
        org: OrgId,
        id: Uuid,
        slot: DriverSlot,
    ) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            let _slot = slot;
            if let Err(error) = self.drive_setup_reset(org, id).await {
                tracing::warn!(%id, code = error.code, "start over stopped");
            }
        })
    }

    /// Runs the queued job `id` to its end. A job another worker drives, or one already ended,
    /// is left alone. A refusal ends the job as failed, the tenant as it was before.
    ///
    /// # Errors
    /// The step that refused.
    pub async fn drive_setup_reset(&self, org: OrgId, id: Uuid) -> Result<(), HrError> {
        let org_units = self.org_units.clone();
        let pool = self.pool.clone();
        let org_uuid = *org.as_uuid();
        let result = with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                // This transaction is the job: setup writes it makes are not refused as resetting.
                sqlx::query("SELECT set_config('app.setup_reset_job', $1, true)")
                    .bind(id.to_string())
                    .execute(tx.as_mut())
                    .await?;
                // One driver per job: another (a resume beside the request's own) returns at once.
                let mine: bool =
                    sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
                        .bind(format!("setup_reset:{id}"))
                        .fetch_one(tx.as_mut())
                        .await?;
                if !mine {
                    return Ok(((), Vec::new()));
                }
                // The job outlasts the serving role's statement and transaction caps, as an apply does.
                crate::import::apply_drive_helpers::lift_serving_cap(tx).await?;
                crate::import::identities::lock_recording(tx, org_uuid).await?;
                let stored: Option<(Value, Value, Uuid)> = sqlx::query_as(
                    "SELECT principal, counts, requested_by FROM setup_resets \
                      WHERE org_id = $1 AND id = $2 AND state = 'queued'",
                )
                .bind(org_uuid)
                .bind(id)
                .fetch_optional(tx.as_mut())
                .await?;
                let Some((principal, counts, requested_by)) = stored else {
                    return Ok(((), Vec::new()));
                };
                let principal: Principal = serde_json::from_value(principal)
                    .map_err(|_| HrError::internal("stored start-over principal is unreadable"))?;
                if !crate::corrections::in_setup(tx, org_uuid).await? {
                    return Err(not_setup());
                }
                if principal.org_id != org || *principal.user_id.as_uuid() != requested_by {
                    return Err(HrError::internal("start-over requester mismatch"));
                }
                super::may_start_over(&principal)?;
                super::require_live_access(tx, &principal).await?;
                let port = org_units
                    .ok_or_else(|| HrError::internal("start over has no org-tree writer"))?;
                let mut events = Vec::new();
                // What stands now; a rollback takes its own people and places with it. It is what the
                // request counted, or the job removes nothing: a write that got past the queued job's
                // refusal, or a job resumed long after its request, fails it.
                let before = counts_in_tx(tx, org_uuid).await?;
                if serde_json::from_value::<SetupResetCounts>(counts.clone()).ok() != Some(before) {
                    return Err(counts_changed());
                }
                let mut done = SetupResetCounts::default();
                // Unlinked first: a linked account holds both a rollback and a setup delete.
                let unlinked = unlink_accounts(tx, org_uuid).await?;
                // A merged identity holds a rollback of its run: the pairs go first, the merged
                // record before the record it was merged into, which it would hold.
                let pairs: Vec<Uuid> = sqlx::query_scalar(
                    "SELECT e.id FROM employees e WHERE e.org_id = $1 AND EXISTS ( \
                       SELECT 1 FROM employee_identity_resolutions r WHERE r.org_id = e.org_id \
                          AND r.merged_into_employee_id IS NOT NULL \
                          AND (r.employee_id = e.id OR r.merged_into_employee_id = e.id)) \
                     ORDER BY e.merged_into_employee_id IS NULL, e.id",
                )
                .bind(org_uuid)
                .fetch_all(tx.as_mut())
                .await?;
                for person in pairs {
                    let (_, event) =
                        setup_delete_in_tx(tx, &principal, person, SETUP_DELETE, (None, true))
                            .await?;
                    events.push(event);
                }
                let runs: Vec<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM data_import_runs WHERE org_id = $1 AND entity_type = 'employee_hr' \
                       AND status = 'APPLIED' ORDER BY applied_at DESC NULLS LAST, created_at DESC",
                )
                .bind(org_uuid)
                .fetch_all(tx.as_mut())
                .await?;
                for run in runs {
                    let rolled = crate::import::rollback::job::setup_rollback_in_tx(
                        tx,
                        &principal,
                        run,
                        Some(port.as_ref()),
                    )
                    .await?;
                    events.extend(rolled);
                    done.runs += 1;
                    progress(&pool, org, id, done).await;
                }
                // Everyone left.
                let people: Vec<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM employees WHERE org_id = $1 \
                      ORDER BY merged_into_employee_id IS NULL, id",
                )
                .bind(org_uuid)
                .fetch_all(tx.as_mut())
                .await?;
                done.people = before.people - i64::try_from(people.len()).unwrap_or(i64::MAX);
                progress(&pool, org, id, done).await;
                for person in people {
                    let (_, event) =
                        setup_delete_in_tx(tx, &principal, person, SETUP_DELETE, (None, true)).await?;
                    events.push(event);
                    done.people += 1;
                    if done.people % 50 == 0 {
                        progress(&pool, org, id, done).await;
                    }
                }
                let actor = crate::setup_removal::actor(&principal);
                let voided = void_structure_in_tx(tx, &actor, SETUP_DELETE, port.as_ref())
                    .await
                    .map_err(entity_error)?;
                events.extend(voided);
                (done.legal_entities, done.workplaces, done.departments) =
                    (before.legal_entities, before.workplaces, before.departments);
                // A rolled-back import's voided records keep their numbers; the same roster takes
                // them again.
                sqlx::query("SELECT setup_reset_release_numbers()")
                    .execute(tx.as_mut())
                    .await?;
                // The import's remembered columns and values: the same file is read afresh.
                sqlx::query("DELETE FROM import_column_memory WHERE org_id = $1")
                    .bind(org_uuid)
                    .execute(tx.as_mut())
                    .await?;
                sqlx::query("DELETE FROM import_value_memory WHERE org_id = $1")
                    .bind(org_uuid)
                    .execute(tx.as_mut())
                    .await?;
                // What the imports staged and recorded that a file or a person typed: the history
                // keeps its run ids, statuses, timestamps and counts. Last: the rollbacks above read
                // the runs' plans.
                sqlx::query("SELECT setup_reset_forget_imports()")
                    .execute(tx.as_mut())
                    .await?;
                // Still queued: a failure recorded meanwhile ends the job, and this one rolls back.
                let ended_now = sqlx::query(
                    "UPDATE setup_resets SET state = 'done', progress = $3, finished_at = now() \
                      WHERE org_id = $1 AND id = $2 AND state = 'queued'",
                )
                .bind(org_uuid)
                .bind(id)
                .bind(json!(done))
                .execute(tx.as_mut())
                .await?;
                if ended_now.rows_affected() != 1 {
                    return Err(HrError::internal("the start-over job ended while it ran"));
                }
                events.push(ended(
                    org,
                    Some(*principal.user_id.as_uuid()),
                    json!({
                        "job_id": id, "state": "done", "counts": counts, "done": done,
                        "accounts_unlinked": unlinked,
                    }),
                )?);
                Ok(((), events))
            })
        })
        .await;
        if let Err(error) = &result {
            let stopped = json!({"status": error.status.as_u16(), "code": error.code});
            with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
                Box::pin(async move {
                    // The job's lock first: a driver that took the job over meanwhile finishes it
                    // before this decides it failed.
                    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
                        .bind(format!("setup_reset:{id}"))
                        .execute(tx.as_mut())
                        .await?;
                    let failed: Option<Uuid> = sqlx::query_scalar(
                        "UPDATE setup_resets SET state = 'failed', error = $3, finished_at = now() \
                          WHERE org_id = $1 AND id = $2 AND state = 'queued' RETURNING requested_by",
                    )
                    .bind(org_uuid)
                    .bind(id)
                    .bind(&stopped)
                    .fetch_optional(tx.as_mut())
                    .await?;
                    // The job's one event: here it ended with nothing changed.
                    let events = failed
                        .map(|by| ended(org, Some(by), json!({"job_id": id, "state": "failed", "error": stopped})))
                        .transpose()?;
                    Ok(((), events.into_iter().collect()))
                })
            })
            .await?;
        }
        result
    }

    /// Drives every queued job a restart left behind; a job another replica drives is skipped
    /// by its lock. Returns how many were picked up.
    ///
    /// # Errors
    /// Only the tenant listing itself.
    pub async fn resume_setup_resets(&self) -> Result<usize, HrError> {
        let orgs: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM platform_list_organizations()")
            // rls-arming: ok id-only tenant discovery; each tenant below uses with_org_conn.
            .fetch_all(&self.pool)
            .await?;
        let mut resumed = 0;
        for org in orgs {
            let org = OrgId::from_uuid(org);
            let queued: Option<Uuid> = with_org_conn::<_, _, HrError>(&self.pool, org, |tx| {
                Box::pin(async move {
                    Ok(sqlx::query_scalar(
                        "SELECT id FROM setup_resets WHERE org_id = $1 AND state = 'queued'",
                    )
                    .bind(org.as_uuid())
                    .fetch_optional(tx.as_mut())
                    .await?)
                })
            })
            .await?;
            if let Some(id) = queued {
                match self.drive_setup_reset(org, id).await {
                    Ok(()) => resumed += 1,
                    Err(error) => {
                        tracing::warn!(%id, code = error.code, "start over resume stopped")
                    }
                }
            }
        }
        Ok(resumed)
    }
}

/// Every sign-in account linked to a person is unlinked: it keeps its account, its grants and,
/// through the account trigger, a person of its own. Pending link requests are superseded, and the
/// unlinked accounts' sessions re-read their authorisation. Returns how many were unlinked.
async fn unlink_accounts(tx: &mut Transaction<'_, Postgres>, org: Uuid) -> Result<i64, HrError> {
    sqlx::query(
        "UPDATE account_link_requests SET status = 'SUPERSEDED' \
          WHERE org_id = $1 AND status = 'PENDING'",
    )
    .bind(org)
    .execute(tx.as_mut())
    .await?;
    let unlinked: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE users SET employee_id = NULL WHERE org_id = $1 AND employee_id IS NOT NULL RETURNING id",
    )
    .bind(org)
    .fetch_all(tx.as_mut())
    .await?;
    sqlx::query(
        "INSERT INTO subject_authz_versions (org_id, user_id, version, session_generation, updated_at) \
         SELECT $1, u, 1, 1, now() FROM unnest($2::uuid[]) AS u \
         ON CONFLICT (org_id, user_id) DO UPDATE \
         SET version = subject_authz_versions.version + 1, updated_at = EXCLUDED.updated_at",
    )
    .bind(org)
    .bind(&unlinked)
    .execute(tx.as_mut())
    .await?;
    Ok(i64::try_from(unlinked.len()).unwrap_or(i64::MAX))
}

/// Writes the job's progress beside its transaction, so the page shows it while the job runs.
/// A failed write only leaves the page a step behind.
async fn progress(pool: &sqlx::PgPool, org: OrgId, id: Uuid, done: SetupResetCounts) {
    let written = with_org_conn::<_, _, HrError>(pool, org, move |tx| {
        Box::pin(async move { write_progress(tx, id, done).await })
    })
    .await;
    if let Err(error) = written {
        tracing::debug!(%id, code = error.code, "start-over progress not written");
    }
}

/// The job's own bookkeeping, not a change to the organisation: no audit event of its own (the
/// job audits what it removes).
async fn write_progress(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    done: SetupResetCounts,
) -> Result<(), HrError> {
    sqlx::query(
        "UPDATE setup_resets SET progress = $2 \
          WHERE org_id = NULLIF(current_setting('app.current_org', true), '')::uuid \
            AND id = $1 AND state = 'queued'",
    )
    .bind(id)
    .bind(json!(done))
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// The one `org.setup_reset` event a job writes when it ends, done or failed.
fn ended(org: OrgId, by: Option<Uuid>, after: Value) -> Result<AuditEvent, HrError> {
    Ok(AuditEvent::new(
        by.map(console_kernel_core::UserId::from_uuid),
        AuditAction::new("org.setup_reset").map_err(HrError::from_kernel)?,
        "organization",
        org.as_uuid().to_string(),
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_org(org)
    .with_snapshots(None, Some(after)))
}
