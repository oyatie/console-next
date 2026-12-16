// SPDX-License-Identifier: LicenseRef-Proprietary
//! Start over (시작부터 다시) during setup: the tenant goes back to an empty setup in one job.
//! Every applied import is rolled back, newest first; every sign-in account linked to a person is
//! unlinked (it keeps its own person and its grants); every person left has their registration
//! cancelled as a setup delete does, merged records first; every legal entity is voided with its
//! workplaces, registrations and units, and every department left is dissolved; the numbers the
//! voided records still hold are freed and the import's remembered columns and values forgotten. The tenant, its accounts, grants and terms stay.
//!
//! The request only queues the job (one at a time per tenant); while it is queued every setup
//! write is refused (`setup_resetting`), and go-live too. The job runs in one transaction under
//! the tenant's recording lock, so it lands whole or not at all; its progress is written beside it
//! as it goes. A job a restart interrupted is resumed by the worker tick.

use console_entity_adapter_postgres::setup_removal::{
    RemovedPlace, Structure, structure_in_tx, void_structure_in_tx,
};
use console_kernel_core::{AuditAction, AuditEvent, OrgId, TraceContext};
use console_platform_authz::Principal;
use console_platform_authz::cedar_pbac::actions::import_rollback::RollbackFacts;
use console_platform_db::{with_audits, with_org_conn};
use http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::import::apply_job::DriverSlot;
use crate::lifecycle::close_plan::types::entity_error;
use crate::registration_void::{SETUP_DELETE, setup_delete_in_tx};
use crate::{HrError, HrService};

fn refused(status: StatusCode, code: &'static str, message: &str) -> HrError {
    HrError {
        errors: None,
        status,
        code,
        message: message.to_owned(),
        refusals: None,
    }
}

/// The refusal of a setup write while the tenant starts over.
pub(crate) fn resetting() -> HrError {
    refused(
        StatusCode::CONFLICT,
        "setup_resetting",
        "the organisation is starting over; try again once it has finished",
    )
}

/// Refuses a setup write while the tenant starts over (any transaction but the job's own).
///
/// # Errors
/// 409 `setup_resetting`, or database faults.
pub(crate) async fn refuse_resetting(tx: &mut Transaction<'_, Postgres>) -> Result<(), HrError> {
    let on: bool = sqlx::query_scalar("SELECT setup_resetting()")
        .fetch_one(tx.as_mut())
        .await?;
    if on { Err(resetting()) } else { Ok(()) }
}

/// What a start over removes, or has removed so far (nothing yet reads as zeros).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SetupResetCounts {
    /// Applied imports rolled back.
    pub runs: i64,
    /// People whose registrations are cancelled.
    pub people: i64,
    pub legal_entities: i64,
    pub workplaces: i64,
    pub departments: i64,
}

/// One start-over job.
#[derive(Debug, Clone, Serialize)]
pub struct SetupResetJob {
    pub id: Uuid,
    /// `queued` (running or waiting), `done` or `failed`.
    pub state: String,
    pub counts: SetupResetCounts,
    pub progress: SetupResetCounts,
    /// The refusal a failed job stopped on: `{status, code}`.
    pub error: Option<Value>,
    #[serde(with = "time::serde::rfc3339")]
    pub requested_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

/// `GET /employees/setup-start-over`: what starting over would remove now, and the latest job.
#[derive(Debug, Serialize)]
pub struct SetupResetView {
    pub counts: SetupResetCounts,
    pub job: Option<SetupResetJob>,
}

type JobRow = (
    Uuid,
    String,
    Value,
    Value,
    Option<Value>,
    OffsetDateTime,
    Option<OffsetDateTime>,
);

fn job(row: JobRow) -> Result<SetupResetJob, HrError> {
    let counts = |v: Value| {
        serde_json::from_value(v)
            .map_err(|_| HrError::internal("stored start-over counts are unreadable"))
    };
    Ok(SetupResetJob {
        id: row.0,
        state: row.1,
        counts: counts(row.2)?,
        progress: counts(row.3)?,
        error: row.4,
        requested_at: row.5,
        finished_at: row.6,
    })
}

const JOB_COLUMNS: &str = "id, state, counts, progress, error, requested_at, finished_at";

/// Everything a start over removes is the setup work of all four doors: the people
/// (org-wide `employee_directory_manage`), departments (`org_unit_manage`), legal entities and
/// workplaces (`legal_entity_manage`, tenant-wide) and the imports (a setup rollback).
fn may_start_over(principal: &Principal) -> Result<(), HrError> {
    crate::setup_removal::may_remove(principal, RemovedPlace::Unit(Uuid::nil()))?;
    crate::setup_removal::may_remove(principal, RemovedPlace::Entity(Uuid::nil()))?;
    crate::import::rollback::enforce(
        principal,
        RollbackFacts {
            actor_holds_permission: true,
            setup: true,
            routed: false,
            other_eligible_holders: 0,
            sole_holder_refuse: false,
            step_up: false,
            filing: true,
            actor_is_requester: true,
        },
    )
}

async fn counts_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
) -> Result<SetupResetCounts, HrError> {
    let (runs, people): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM data_import_runs WHERE org_id = $1 \
                   AND entity_type = 'employee_hr' AND status = 'APPLIED'), \
                (SELECT count(*) FROM employees WHERE org_id = $1)",
    )
    .bind(org)
    .fetch_one(tx.as_mut())
    .await?;
    let Structure {
        legal_entities,
        workplaces,
        departments,
    } = structure_in_tx(tx).await.map_err(entity_error)?;
    Ok(SetupResetCounts {
        runs,
        people,
        legal_entities,
        workplaces,
        departments,
    })
}

async fn latest(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
) -> Result<Option<SetupResetJob>, HrError> {
    let row: Option<JobRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {JOB_COLUMNS} FROM setup_resets WHERE org_id = $1 ORDER BY requested_at DESC LIMIT 1"
    )))
    .bind(org)
    .fetch_optional(tx.as_mut())
    .await?;
    row.map(job).transpose()
}

fn not_setup() -> HrError {
    refused(
        StatusCode::CONFLICT,
        "phase_not_setup",
        "starting over is only possible before go-live",
    )
}

impl HrService {
    /// What starting over would remove now, and the latest job (its progress while it runs).
    ///
    /// # Errors
    /// 403 without the four doors; 409 `phase_not_setup` after go-live.
    pub async fn setup_reset_view(&self, principal: &Principal) -> Result<SetupResetView, HrError> {
        may_start_over(principal)?;
        let org = *principal.org_id.as_uuid();
        with_org_conn::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                let phase: Option<String> =
                    sqlx::query_scalar("SELECT phase FROM tenant_phase WHERE org_id = $1")
                        .bind(org)
                        .fetch_optional(tx.as_mut())
                        .await?;
                if phase.as_deref() != Some("SETUP") {
                    return Err(not_setup());
                }
                Ok(SetupResetView {
                    counts: counts_in_tx(tx, org).await?,
                    job: latest(tx, org).await?,
                })
            })
        })
        .await
    }

    /// Queues a start over and starts driving it. No confirmation travels: the one dialog asks.
    ///
    /// # Errors
    /// 403 without the four doors; 409 `phase_not_setup` after go-live, `import_applying`
    /// while an import applies (or holds the recording lock), `import_rollback_queued` while a
    /// rollback job waits, `setup_resetting` while another start over runs; 503
    /// `import_apply_busy` when every driver slot is taken.
    pub async fn start_setup_reset(&self, principal: Principal) -> Result<SetupResetJob, HrError> {
        may_start_over(&principal)?;
        let slot = DriverSlot::take()?;
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        let stored = serde_json::to_value(&principal)
            .map_err(|_| HrError::internal("start-over principal"))?;
        let started = with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                // A job running holds the recording lock: say so, rather than name an import.
                refuse_resetting(tx).await?;
                // The recording lock first, as an apply, a rollback and a removal take it.
                if !crate::import::identities::lock_recording_within(tx, org_uuid, "2s").await? {
                    return Err(refused(
                        StatusCode::CONFLICT,
                        "import_applying",
                        "an import is applying or rolling back; start over once it has finished",
                    ));
                }
                // FOR UPDATE: setup writes in flight (they read the phase FOR SHARE) finish first;
                // every later one sees the queued job and is refused.
                let phase: Option<(String, bool)> = sqlx::query_as(
                    "SELECT phase, setup_resetting() FROM tenant_phase WHERE org_id = $1 FOR UPDATE",
                )
                .bind(org_uuid)
                .fetch_optional(tx.as_mut())
                .await?;
                match phase {
                    Some((_, true)) => return Err(resetting()),
                    Some((phase, false)) if phase == "SETUP" => {}
                    _ => return Err(not_setup()),
                }
                if let Some(code) = crate::setup_removal::people::busy(tx, org_uuid).await? {
                    return Err(refused(
                        StatusCode::CONFLICT,
                        code,
                        "an import is applying or rolling back; start over once it has finished",
                    ));
                }
                let counts = counts_in_tx(tx, org_uuid).await?;
                let row: JobRow = sqlx::query_as(sqlx::AssertSqlSafe(format!(
                    "INSERT INTO setup_resets (org_id, state, counts, requested_by, principal) \
                     VALUES ($1, 'queued', $2, $3, $4) RETURNING {JOB_COLUMNS}"
                )))
                .bind(org_uuid)
                .bind(json!(counts))
                .bind(*principal.user_id.as_uuid())
                .bind(&stored)
                .fetch_one(tx.as_mut())
                .await?;
                Ok((job(row)?, Vec::new()))
            })
        })
        .await?;
        self.clone().spawn_setup_reset(org, started.id, slot);
        Ok(started)
    }

    /// Drives the job in the background, holding `slot` until it ends.
    pub fn spawn_setup_reset(self, org: OrgId, id: Uuid, slot: DriverSlot) {
        tokio::spawn(async move {
            let _slot = slot;
            if let Err(error) = self.drive_setup_reset(org, id).await {
                tracing::warn!(%id, code = error.code, "start over stopped");
            }
        });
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
                crate::import::identities::lock_recording(tx, org_uuid).await?;
                let stored: Option<(Value, Value)> = sqlx::query_as(
                    "SELECT principal, counts FROM setup_resets \
                      WHERE org_id = $1 AND id = $2 AND state = 'queued'",
                )
                .bind(org_uuid)
                .bind(id)
                .fetch_optional(tx.as_mut())
                .await?;
                let Some((principal, counts)) = stored else {
                    return Ok(((), Vec::new()));
                };
                let principal: Principal = serde_json::from_value(principal)
                    .map_err(|_| HrError::internal("stored start-over principal is unreadable"))?;
                if !crate::corrections::in_setup(tx, org_uuid).await? {
                    return Err(not_setup());
                }
                let port = org_units
                    .ok_or_else(|| HrError::internal("start over has no org-tree writer"))?;
                let mut events = Vec::new();
                // What stands now; a rollback takes its own people and places with it.
                let before = counts_in_tx(tx, org_uuid).await?;
                let mut done = SetupResetCounts::default();
                // Unlinked first: a linked account holds both a rollback and a setup delete.
                let unlinked = unlink_accounts(tx, org_uuid).await?;
                let runs: Vec<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM data_import_runs WHERE org_id = $1 AND entity_type = 'employee_hr' \
                       AND status = 'APPLIED' ORDER BY applied_at DESC NULLS LAST, created_at DESC",
                )
                .bind(org_uuid)
                .fetch_all(tx.as_mut())
                .await?;
                for run in runs {
                    let rolled = crate::import::rollback::setup_rollback_in_tx(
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
                // A merged record before the record it was merged into, which it would hold.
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
                        setup_delete_in_tx(tx, &principal, person, SETUP_DELETE, None).await?;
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
                for memory in ["import_column_memory", "import_value_memory"] {
                    sqlx::query(sqlx::AssertSqlSafe(format!(
                        "DELETE FROM {memory} WHERE org_id = $1"
                    )))
                    .bind(org_uuid)
                    .execute(tx.as_mut())
                    .await?;
                }
                sqlx::query(
                    "UPDATE setup_resets SET state = 'done', progress = $3, finished_at = now() \
                      WHERE org_id = $1 AND id = $2",
                )
                .bind(org_uuid)
                .bind(id)
                .bind(json!(done))
                .execute(tx.as_mut())
                .await?;
                events.push(
                    AuditEvent::new(
                        Some(principal.user_id),
                        AuditAction::new("org.setup_reset").map_err(HrError::from_kernel)?,
                        "organization",
                        org_uuid.to_string(),
                        TraceContext::generate(),
                        OffsetDateTime::now_utc(),
                    )
                    .with_org(org)
                    .with_snapshots(
                        None,
                        Some(json!({
                            "job_id": id, "counts": counts, "done": done,
                            "accounts_unlinked": unlinked,
                        })),
                    ),
                );
                Ok(((), events))
            })
        })
        .await;
        if let Err(error) = &result {
            let stopped = json!({"status": error.status.as_u16(), "code": error.code});
            with_org_conn::<_, _, HrError>(&self.pool, org, move |tx| {
                Box::pin(async move {
                    sqlx::query(
                        "UPDATE setup_resets SET state = 'failed', error = $3, finished_at = now() \
                          WHERE org_id = $1 AND id = $2 AND state = 'queued'",
                    )
                    .bind(org_uuid)
                    .bind(id)
                    .bind(stopped)
                    .execute(tx.as_mut())
                    .await?;
                    Ok(())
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
        Box::pin(async move {
            sqlx::query(
                "UPDATE setup_resets SET progress = $3 WHERE org_id = $1 AND id = $2 AND state = 'queued'",
            )
            .bind(org.as_uuid())
            .bind(id)
            .bind(json!(done))
            .execute(tx.as_mut())
            .await?;
            Ok(())
        })
    })
    .await;
    if let Err(error) = written {
        tracing::debug!(%id, code = error.code, "start-over progress not written");
    }
}
