//! W11 (decisions #27, #28): the employee import apply as a job. The route
//! checks everything a refusal needs synchronously (digest, unsettled rows,
//! row limit), records the job on the run (`apply_job`) and returns; a driver
//! then runs the protected batch and every settle chunk in one audited transaction.
//! Counts publish separately; failure leaves no imported writes.
//! Every write is idempotent, so a job whose process died is resumed by the
//! schedule loop (settle phase) or by the operator re-sending the apply.

use std::sync::atomic::{AtomicUsize, Ordering};

use console_kernel_core::{AuditAction, AuditEvent, OrgId, TraceContext, UserId};
use console_settings_domain::SettingKey;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Postgres;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::HrError;
use crate::import::apply::apply_support_reference;
use crate::import::apply_report::held_rows;
use crate::import::caps::settings_in_tx;
use crate::import::types::EmployeeImportReport;

pub use crate::import::settle::SETTLE_CHUNK_ROWS;

/// Seconds after which a running job with no heartbeat is resumed: longer
/// than a whole apply at `import.apply.max_rows`. The run row stays locked
/// throughout the apply, so the resume scan skips even a driver past this lease.
pub const STALE_AFTER_SECS: i32 = 300;

/// Apply drivers one process runs at once (#28 load shedding: the next
/// request is 503 `import_apply_busy` with `Retry-After`).
/// a per-process cap; a tenant-fair queue if many tenants import at once.
pub const MAX_DRIVERS: usize = 2;
/// The `Retry-After` of `import_apply_busy`, in seconds.
pub const RETRY_AFTER_SECS: u32 = 15;

static DRIVERS: AtomicUsize = AtomicUsize::new(0);

/// One of the [`MAX_DRIVERS`] driver slots; released on drop.
#[derive(Debug)]
pub struct DriverSlot(());

impl DriverSlot {
    /// A free slot, or 503 `import_apply_busy`.
    ///
    /// # Errors
    /// `import_apply_busy` when every slot is taken.
    pub fn take() -> Result<Self, HrError> {
        DRIVERS
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_DRIVERS).then_some(n + 1)
            })
            .map(|_| Self(()))
            .map_err(|_| HrError {
                errors: None,
                status: http::StatusCode::SERVICE_UNAVAILABLE,
                code: "import_apply_busy",
                message: format!(
                    "too many imports are being applied; retry in {RETRY_AFTER_SECS} s"
                ),
                refusals: None,
            })
    }
}

impl Drop for DriverSlot {
    fn drop(&mut self) {
        DRIVERS.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The job of a run, as stored and as `GET …/apply` returns it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyJob {
    pub run_id: Uuid,
    /// `queued`, `applying`, `settling`, `done`, `failed`.
    pub state: String,
    pub dry_run_digest: String,
    pub requested_by: Uuid,
    #[serde(default)]
    pub skip_unresolved: bool,
    /// Plan rows the settle covers, and how many are done.
    pub total: usize,
    pub done: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<EmployeeImportReport>,
    /// Only the code, fixed message and support reference of a failed job.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_error"
    )]
    pub error: Option<Value>,
}

fn safe_error(error: &Value) -> Value {
    let code = error["code"].as_str().unwrap_or("internal");
    let message = match code {
        "internal" => "internal server error",
        "unavailable" | "service_unavailable" => "service temporarily unavailable",
        "import_apply_timed_out" => {
            "the import exceeded the server time limit; nothing was written"
        }
        "import_apply_forbidden" => "the import command was not admitted",
        _ => "the import could not be applied; run the dry run again",
    };
    let mut safe = json!({ "code": code, "message": message });
    if let Some(reference) = error["support_ref"].as_str() {
        safe["support_ref"] = reference.into();
    }
    safe
}

// Previously stored jobs may contain driver messages and arbitrary refusal values.
fn deserialize_error<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Value>, D::Error> {
    Ok(Option::<Value>::deserialize(deserializer)?
        .as_ref()
        .map(safe_error))
}

impl ApplyJob {
    #[must_use]
    pub fn queued(run_id: Uuid, digest: &str, actor: UserId) -> Self {
        Self {
            run_id,
            state: "queued".into(),
            dry_run_digest: digest.to_owned(),
            requested_by: *actor.as_uuid(),
            skip_unresolved: false,
            total: 0,
            done: 0,
            report: None,
            error: None,
        }
    }

    #[must_use]
    pub fn running(&self) -> bool {
        matches!(self.state.as_str(), "queued" | "applying" | "settling")
    }

    #[must_use]
    pub fn failed(mut self, error: &HrError) -> Self {
        self.state = "failed".into();
        self.error = Some(safe_error(&json!({
            "code": error.code,
            "support_ref": apply_support_reference(),
        })));
        self
    }
}

/// The run's job, if one was ever started, its report with the [`held_rows`]: every answer that
/// carries a report has it from here, so none leaves out what the import did not write.
pub async fn read_job(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
) -> Result<Option<ApplyJob>, HrError> {
    let job: Option<Value> =
        sqlx::query_scalar("SELECT apply_job FROM data_import_runs WHERE org_id = $1 AND id = $2")
            .bind(org)
            .bind(run)
            .fetch_optional(tx.as_mut())
            .await?
            .flatten();
    let mut job: Option<ApplyJob> = job
        .map(serde_json::from_value)
        .transpose()
        .map_err(|_| HrError::internal("stored import apply job is unreadable"))?;
    if let Some(report) = job.as_mut().and_then(|job| job.report.as_mut()) {
        report.held_rows = held_rows(tx, org, run).await?;
    }
    Ok(job)
}

/// Stores `job` and stamps the heartbeat.
pub async fn write_job(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    job: &ApplyJob,
) -> Result<(), HrError> {
    sqlx::query(
        "UPDATE data_import_runs SET apply_job = $3, apply_heartbeat_at = now(), updated_at = now() \
          WHERE org_id = $1 AND id = $2",
    )
    .bind(org)
    .bind(job.run_id)
    .bind(json!(job))
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// The audit row a job writes with each step: the run's realtime event
/// (`data_import_run` / `data_import.apply.progress`; ids and counts only).
///
/// # Errors
/// Only for an invalid action code (never, it is a literal).
pub fn progress_audit(org: OrgId, job: &ApplyJob) -> Result<AuditEvent, HrError> {
    Ok(AuditEvent::new(
        Some(UserId::from_uuid(job.requested_by)),
        AuditAction::new("data_import.apply.progress").map_err(HrError::from_kernel)?,
        "data_import_run",
        job.run_id.to_string(),
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_source(console_kernel_core::AuditSource::Import)
    .with_org(org)
    .with_snapshots(
        None,
        Some(json!({
            "run_id": job.run_id,
            "state": job.state,
            "done": job.done,
            "total": job.total,
            "error": job.error.as_ref().map(|e| e["code"].clone()),
        })),
    ))
}

/// Current people one run applies for this tenant (`import.apply.max_rows`).
///
/// # Errors
/// Internal when the setting does not resolve; a database fault.
pub async fn current_people_limit(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
) -> Result<i64, HrError> {
    let key = SettingKey::ImportApplyMaxRows;
    settings_in_tx(tx, org, &[key])
        .await?
        .get(&key)
        .and_then(|v| v.as_int())
        .ok_or_else(|| HrError::internal("import.apply.max_rows did not resolve"))
}

/// 422 `import_row_limit` when the run has more candidate rows than
/// `import.apply.max_rows` (#28: work per run is bounded).
///
/// # Errors
/// `import_row_limit` with `{max, rows}`.
/// The run's rows that count against `import.apply.max_rows`: current
/// people only. r3:hire-17: former employees (an exit date on the row) come in
/// the same run apart from the cap, so a 2,000-person tenant migrates its
/// staff and its former-employee sheet in one pass (#28).
pub async fn require_row_limit(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
) -> Result<(), HrError> {
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM data_import_rows \
          WHERE org_id = $1 AND run_id = $2 AND row_status = 'CANDIDATE' \
            AND COALESCE(canonical_row->'canonical'->>'employment_status', '') <> 'EXITED'",
    )
    .bind(org)
    .bind(run)
    .fetch_one(tx.as_mut())
    .await?;
    within_row_limit(tx, org, rows).await
}

/// The same limit on `rows` current people, as a run's answers leave them.
///
/// # Errors
/// `import_row_limit` with `{max, rows}`.
pub async fn within_row_limit(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    rows: i64,
) -> Result<(), HrError> {
    let max = current_people_limit(tx, org).await?;
    if rows > max {
        return Err(HrError {
            errors: None,
            status: http::StatusCode::UNPROCESSABLE_ENTITY,
            code: "import_row_limit",
            message: format!(
                "the run has {rows} rows; at most {max} are applied at once (import.apply.max_rows); split the file"
            ),
            refusals: Some(Box::new(json!([{ "max": max, "rows": rows }]))),
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "apply_job_tests.rs"]
mod error_tests;

#[cfg(test)]
mod tests {
    use super::DriverSlot;

    /// #28 load shedding: past [`super::MAX_DRIVERS`] the next apply is 503
    /// `import_apply_busy` (the route adds `Retry-After`), until one frees.
    #[test]
    fn a_driver_past_the_cap_is_shed_until_one_frees() {
        let first = DriverSlot::take();
        let second = DriverSlot::take();
        assert!(first.is_ok() && second.is_ok());
        let shed = DriverSlot::take()
            .err()
            .map(|e| (e.status.as_u16(), e.code));
        assert_eq!(shed, Some((503, "import_apply_busy")));
        drop(first);
        assert!(DriverSlot::take().is_ok());
    }
}
