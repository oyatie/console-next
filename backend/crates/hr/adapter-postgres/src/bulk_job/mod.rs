// SPDX-License-Identifier: LicenseRef-Proprietary
//! A bulk act on people as a background job, in the shape mass actions take elsewhere (submit once, 202 and a job to
//! follow). The submit names everyone, by id or by a roster filter resolved under the caller's scope and frozen into
//! the job's items, and answers at once. A driver then works through the items in batches sized from the act's
//! measured cost per person, each batch one transaction that claims its items (`SKIP LOCKED`), applies the act to
//! each person under a savepoint and writes their outcome beside their change. A crash rolls back both, so a resumed
//! job applies each person once. One job of an act runs per tenant at a time; the others wait queued.

mod act;
mod drive;
mod read;
mod resume;
mod submit;

use console_kernel_core::{AuditAction, AuditEvent, OrgId, TraceContext, UserId};
use console_platform_authz::Feature;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::HrError;

pub use drive::BulkJobStep;
pub use read::{BulkJobItem, BulkJobItemPage, BulkJobItemsQuery, BulkJobList};
pub use submit::resolve_targets;
pub(crate) use submit::{insert, replay};

/// The most people one job names: one submit transaction writes them all.
pub const MAX_JOB_ITEMS: usize = 50_000;

/// The time one batch transaction aims for: a sixth of the serving role's 30 s statement timeout and a ninth of its
/// 45 s transaction timeout, so a slower database still finishes each batch well inside both.
pub(super) const BATCH_TARGET_MS: u32 = 5_000;

/// People per batch for an act costing `cost_ms` a person: the target over the cost, down to a multiple of ten.
const fn batch_size(cost_ms: u32) -> usize {
    let size = (BATCH_TARGET_MS / cost_ms / 10 * 10) as usize;
    if size == 0 { 1 } else { size }
}

/// A batch with no new heartbeat for this long has no live driver; the schedule loop drives the job again.
pub const STALE_AFTER_SECS: i32 = 60;

/// What a bulk job does to each person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkAct {
    /// During setup, a registration cancelled as `DELETE /employees/{id}` cancels one.
    SetupDelete,
    /// An exit reported for each person, as `POST /hr/exit-cases` reports one.
    Exit,
}

impl BulkAct {
    pub const ALL: [Self; 2] = [Self::SetupDelete, Self::Exit];

    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::SetupDelete => "setup_delete",
            Self::Exit => "exit_report",
        }
    }

    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|act| act.code() == code)
    }

    /// The worst cost measured for one person, in milliseconds.
    const fn cost_ms(self) -> u32 {
        match self {
            // 180 imported people took 14.0 s on a debug build and a contended database: 78 ms a person, the
            // worst measured (people registered one by one cost about a quarter of that).
            Self::SetupDelete => 78,
            // 500 people in one request took 42.50 ms each on a debug build.
            Self::Exit => 43,
        }
    }

    #[must_use]
    pub const fn batch_size(self) -> usize {
        batch_size(self.cost_ms())
    }

    /// The key that lets someone besides the submitter read or stop the act's jobs, held over the whole tenant.
    #[must_use]
    pub const fn feature(self) -> Feature {
        match self {
            Self::SetupDelete => Feature::EmployeeDirectoryManage,
            Self::Exit => Feature::ExitCaseReport,
        }
    }

    /// The batch's audit action and target type, written once when the job ends, with its counts.
    const fn batch_event(self) -> (&'static str, &'static str) {
        match self {
            Self::SetupDelete => ("employee.setup_delete.bulk", "employee_setup_delete_batch"),
            Self::Exit => ("employee.exit.bulk_report", "employee_exit_report_batch"),
        }
    }
}

/// A job as the reads return it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct EmployeeBulkJob {
    pub id: Uuid,
    pub act: String,
    /// `queued`, `running`, `stopping`, `stopped`, `cancelled`, `done` or `failed`.
    pub state: String,
    pub total: i32,
    pub done: i32,
    pub refused: i32,
    pub failed: i32,
    /// People not reached yet: still to come while the job runs, left untouched once it ended early.
    pub pending: i32,
    /// `{code, message}` once failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
    #[serde(skip)]
    pub requested_by: Uuid,
    #[serde(skip)]
    pub stopped_by: Option<Uuid>,
}

const JOB_COLUMNS: &str = "id, act, state, total, done, refused, failed, error, created_at, started_at, \
     finished_at, requested_by, stopped_by";
/// What an ended job forgets: what it applied (a note about the people) and the grants it acted with. Replay keys on
/// the request fingerprint, and nothing drives an ended job.
const FORGET: &str = "params = '{}', principal = '{}'";

fn job_from_row(row: &sqlx::postgres::PgRow) -> Result<EmployeeBulkJob, HrError> {
    let (total, done, refused, failed): (i32, i32, i32, i32) = (
        row.try_get("total")?,
        row.try_get("done")?,
        row.try_get("refused")?,
        row.try_get("failed")?,
    );
    Ok(EmployeeBulkJob {
        id: row.try_get("id")?,
        act: row.try_get("act")?,
        state: row.try_get("state")?,
        total,
        done,
        refused,
        failed,
        pending: total - done - refused - failed,
        error: row.try_get("error")?,
        created_at: row.try_get("created_at")?,
        started_at: row.try_get("started_at")?,
        finished_at: row.try_get("finished_at")?,
        requested_by: row.try_get("requested_by")?,
        stopped_by: row.try_get("stopped_by")?,
    })
}

/// The job's realtime event (`employee_bulk_job`; ids and counts only), written with every change of the job: by
/// whoever asked for the change (a stop), else by the submitter it runs for.
fn progress_event(org: OrgId, job: &EmployeeBulkJob) -> Result<AuditEvent, HrError> {
    let actor = match job.state.as_str() {
        "stopping" | "stopped" | "cancelled" => job.stopped_by.unwrap_or(job.requested_by),
        _ => job.requested_by,
    };
    Ok(AuditEvent::new(
        Some(UserId::from_uuid(actor)),
        AuditAction::new("employee.bulk_job.progress").map_err(HrError::from_kernel)?,
        "employee_bulk_job",
        job.id.to_string(),
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_org(org)
    .with_snapshots(
        None,
        Some(json!({
            "job_id": job.id,
            "act": job.act,
            "state": job.state,
            "total": job.total,
            "done": job.done,
            "refused": job.refused,
            "failed": job.failed,
            "error": job.error.as_ref().map(|e| e["code"].clone()),
        })),
    ))
}

/// The one batch event of a job that ended, with the whole job's counts, as the synchronous request writes per batch.
/// The submitter is its actor; a stop names who asked for it.
fn batch_event(act: BulkAct, org: OrgId, job: &EmployeeBulkJob) -> Result<AuditEvent, HrError> {
    let (action, target) = act.batch_event();
    Ok(AuditEvent::new(
        Some(UserId::from_uuid(job.requested_by)),
        AuditAction::new(action).map_err(HrError::from_kernel)?,
        target,
        job.id.to_string(),
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_org(org)
    .with_snapshots(
        None,
        Some(json!({
            "job_id": job.id,
            "state": job.state,
            "stopped_by": job.stopped_by,
            "requested": job.total,
            "done": job.done,
            "refused": job.refused,
            "failed": job.failed,
            "not_reached": job.pending,
        })),
    ))
}

/// The submitter's subject version and session generation: stored at submit and read again before every batch, so
/// an account deactivated, or ended by a due exit, mid-job stops it before the next person. Their grants themselves
/// are read live by each batch (`drive::open_batch`).
async fn authority(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: Uuid,
    user: Uuid,
) -> Result<String, HrError> {
    Ok(sqlx::query_scalar(
        "SELECT concat_ws(':', \
           COALESCE((SELECT version FROM subject_authz_versions WHERE org_id = $1 AND user_id = $2), 0), \
           COALESCE((SELECT session_generation FROM subject_authz_versions WHERE org_id = $1 AND user_id = $2), 0))",
    )
    .bind(org)
    .bind(user)
    .fetch_one(tx.as_mut())
    .await?)
}

#[cfg(test)]
mod tests {
    use super::{BulkAct, batch_size};

    /// Each batch's measured cost stays near the five-second target: never above it, never rounded to nothing.
    #[test]
    fn a_batch_is_the_target_over_the_cost_per_person_down_to_ten() {
        assert_eq!(batch_size(78), 60);
        assert_eq!(batch_size(17), 290);
        assert_eq!(batch_size(10_000), 1);
        assert_eq!(BulkAct::SetupDelete.batch_size(), 60);
        assert!(BulkAct::SetupDelete.batch_size() as u32 * 78 <= 5_000);
        assert_eq!(BulkAct::Exit.batch_size(), 110);
    }

    #[test]
    fn an_act_reads_back_from_its_code_and_an_unknown_one_does_not() {
        assert_eq!(
            BulkAct::from_code("setup_delete"),
            Some(BulkAct::SetupDelete)
        );
        assert_eq!(BulkAct::from_code("exit_report"), Some(BulkAct::Exit));
        assert_eq!(BulkAct::from_code("exit"), None);
    }
}

#[cfg(test)]
mod live_door_tests {
    use super::BulkAct;
    use console_platform_request_context::record_access::live::BULK_JOB_KEYS;

    /// A live stream decides a job's door from its own copy of the act table; both must name the same acts and
    /// keys, or a new act's progress silently reaches nobody but its submitter.
    #[test]
    fn the_live_doors_name_every_act_with_the_key_its_rest_read_uses() {
        let rest: Vec<_> = BulkAct::ALL
            .iter()
            .map(|act| (act.code(), act.feature()))
            .collect();
        assert_eq!(BULK_JOB_KEYS.to_vec(), rest);
    }
}
