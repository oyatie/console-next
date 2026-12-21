// SPDX-License-Identifier: LicenseRef-Proprietary
//! Start over during setup: the tenant goes back to an empty setup in one job.
//! Every applied import is rolled back, newest first; every sign-in account linked to a person is
//! unlinked (it keeps its own person and its grants); every person left has their registration
//! cancelled as a setup delete does, merged records first; every legal entity is voided with its
//! workplaces, registrations and units, and every department left is dissolved; the numbers the
//! voided records still hold are freed and the import's remembered columns and values forgotten,
//! as is everything the imports staged and recorded that a file or a person typed (the history
//! keeps its run ids, statuses, timestamps and counts; every run not applied is failed). The
//! tenant, its accounts, grants and terms stay.
//!
//! The request only queues the job (one at a time per tenant); while it is queued every setup
//! write is refused (`setup_resetting`), and go-live too. The job runs in one transaction under
//! the tenant's recording lock, so it lands whole or not at all; its progress is written beside it
//! as it goes. A job a restart interrupted is resumed by the worker tick.

use console_entity_adapter_postgres::setup_removal::{RemovedPlace, Structure, structure_in_tx};
use console_platform_authz::cedar_pbac::actions::import_rollback::RollbackFacts;
use console_platform_authz::{Feature, Principal};
use console_platform_db::{with_audits, with_org_conn};
use http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

mod job;

use crate::import::apply_job::DriverSlot;
use crate::lifecycle::close_plan::types::entity_error;
use crate::{HrError, HrService};

pub(super) fn refused(status: StatusCode, code: &'static str, message: &str) -> HrError {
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

/// Refuses a setup write while the tenant starts over (any transaction but the job's own). The
/// phase row is locked first and the job read in a statement of its own: a statement that waited
/// on the request's lock keeps the snapshot it took before waiting, and would miss the job.
///
/// # Errors
/// 409 `setup_resetting`, or database faults.
pub(crate) async fn refuse_resetting(tx: &mut Transaction<'_, Postgres>) -> Result<(), HrError> {
    sqlx::query(
        "SELECT 1 FROM tenant_phase \
          WHERE org_id = NULLIF(current_setting('app.current_org', true), '')::uuid FOR SHARE",
    )
    .execute(tx.as_mut())
    .await?;
    resetting_now(tx).await
}

/// The job check alone, for a caller that has just locked the phase row itself.
///
/// # Errors
/// 409 `setup_resetting`, or database faults.
pub(crate) async fn resetting_now(tx: &mut Transaction<'_, Postgres>) -> Result<(), HrError> {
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

/// `POST /employees/setup-start-over`: the counts the dialog showed, every one required.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupResetRequest {
    pub runs: i64,
    pub people: i64,
    pub legal_entities: i64,
    pub workplaces: i64,
    pub departments: i64,
}

impl From<SetupResetRequest> for SetupResetCounts {
    fn from(shown: SetupResetRequest) -> Self {
        Self {
            runs: shown.runs,
            people: shown.people,
            legal_entities: shown.legal_entities,
            workplaces: shown.workplaces,
            departments: shown.departments,
        }
    }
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

pub(super) type JobRow = (
    Uuid,
    String,
    Value,
    Value,
    Option<Value>,
    OffsetDateTime,
    Option<OffsetDateTime>,
);

pub(super) fn job(row: JobRow) -> Result<SetupResetJob, HrError> {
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

pub(super) const JOB_COLUMNS: &str =
    "id, state, counts, progress, error, requested_at, finished_at";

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

/// Re-read tenant-wide authority for the whole reset, including import rollback,
/// which needs employee directory management. A queued principal is not a live grant.
async fn require_live_access(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
) -> Result<(), HrError> {
    crate::lifecycle::action_refusals::require_tenant_permissions(
        tx,
        principal,
        &[
            Feature::EmployeeDirectoryManage,
            Feature::OrgUnitManage,
            Feature::LegalEntityManage,
        ],
    )
    .await
}

pub(super) async fn counts_in_tx(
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

/// What starting over removes is no longer what was shown (the request) or counted (the job).
pub(super) fn counts_changed() -> HrError {
    refused(
        StatusCode::CONFLICT,
        "setup_start_over_counts_changed",
        "what starting over removes changed since the dialog read it; read again",
    )
}

pub(super) fn not_setup() -> HrError {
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
        let principal = principal.clone();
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
                require_live_access(tx, &principal).await?;
                Ok(SetupResetView {
                    counts: counts_in_tx(tx, org).await?,
                    job: latest(tx, org).await?,
                })
            })
        })
        .await
    }

    /// Queues a start over and drives it, answering once it ends or after ten seconds, whichever is
    /// first. The one dialog asks; its request carries the counts it showed (`shown`), and the
    /// start over removes those or nothing.
    ///
    /// # Errors
    /// 403 without the four doors; 409 `phase_not_setup` after go-live, `import_applying`
    /// while an import applies (or holds the recording lock), `import_rollback_queued` while a
    /// rollback job waits, `setup_resetting` while another start over runs,
    /// `setup_start_over_counts_changed` when the counts are no longer `shown`; 503
    /// `import_apply_busy` when every driver slot is taken.
    pub async fn start_setup_reset(
        &self,
        principal: Principal,
        shown: SetupResetCounts,
    ) -> Result<SetupResetJob, HrError> {
        may_start_over(&principal)?;
        let slot = DriverSlot::take()?;
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        let stored = serde_json::to_value(&principal)
            .map_err(|_| HrError::internal("start-over principal"))?;
        let started = with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                // A job running holds the recording lock: say so, rather than name an import.
                resetting_now(tx).await?;
                // The recording lock first, as an apply, a rollback and a removal take it.
                if !crate::import::identities::lock_recording_within(tx, org_uuid, "2s").await? {
                    return Err(refused(
                        StatusCode::CONFLICT,
                        "import_applying",
                        "an import is applying or rolling back; start over once it has finished",
                    ));
                }
                // FOR UPDATE: setup writes in flight (they lock the phase row FOR SHARE) finish
                // first; every later one sees the queued job and is refused. The job is read after
                // the wait, in a statement of its own.
                let phase: Option<String> = sqlx::query_scalar(
                    "SELECT phase FROM tenant_phase WHERE org_id = $1 FOR UPDATE",
                )
                .bind(org_uuid)
                .fetch_optional(tx.as_mut())
                .await?;
                resetting_now(tx).await?;
                if phase.as_deref() != Some("SETUP") {
                    return Err(not_setup());
                }
                require_live_access(tx, &principal).await?;
                if let Some(code) = crate::setup_removal::people::busy(tx, org_uuid).await? {
                    return Err(refused(
                        StatusCode::CONFLICT,
                        code,
                        "an import is applying or rolling back; start over once it has finished",
                    ));
                }
                let counts = counts_in_tx(tx, org_uuid).await?;
                // Read after the phase lock, as the job will find it: another admin's import that
                // landed since the dialog read the counts is not removed unseen.
                if counts != shown {
                    return Err(counts_changed());
                }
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
        // Most setups end in moments: wait that long and answer with how the job ended, so the page
        // shows it without a live hint (Home holds those); a longer job answers queued and runs on.
        let id = started.id;
        let driver = self.clone().spawn_setup_reset(org, id, slot);
        if tokio::time::timeout(std::time::Duration::from_secs(10), driver)
            .await
            .is_err()
        {
            return Ok(started);
        }
        with_org_conn::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                latest(tx, org_uuid)
                    .await?
                    .ok_or_else(|| HrError::internal("the start-over job is gone"))
            })
        })
        .await
    }
}
