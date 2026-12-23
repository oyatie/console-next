// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who drives a bulk job: a driver started at submit while a slot is free, the schedule loop's pass for a job whose
//! driver died or never started, and the bound on steps that keep failing.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use console_kernel_core::OrgId;
use console_platform_db::{with_audits, with_org_conn};
use serde_json::json;
use uuid::Uuid;

use super::drive::end;
use super::{BATCH_TARGET_MS, BulkAct, STALE_AFTER_SECS};
use crate::{HrError, HrService};

/// Steps in a row that may fail outside any one person (a lost connection, a timed-out batch) before the job fails:
/// each is retried a minute later; past this the failure is the job's, not a passing one.
const MAX_FAILED_STEPS: i32 = 3;

/// Bulk job drivers one process runs at once, apart from every other job kind's: a job waiting for a driver is
/// queued, never refused, and the schedule loop drives it.
const MAX_DRIVERS: usize = 2;
static DRIVERS: AtomicUsize = AtomicUsize::new(0);

/// One of the [`MAX_DRIVERS`] driver slots; released on drop.
struct DriverSlot(());

impl DriverSlot {
    fn take() -> Option<Self> {
        DRIVERS
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_DRIVERS).then_some(n + 1)
            })
            .ok()
            .map(|_| Self(()))
    }
}

impl Drop for DriverSlot {
    fn drop(&mut self) {
        DRIVERS.fetch_sub(1, Ordering::AcqRel);
    }
}

impl HrService {
    /// Drives the tenant's jobs of `act` on their own task, while a driver slot is free; with none, the schedule
    /// loop drives them.
    pub fn spawn_bulk_jobs(&self, org: OrgId, act: BulkAct) {
        let Some(slot) = DriverSlot::take() else {
            return;
        };
        let this = self.clone();
        tokio::spawn(async move {
            let _slot = slot;
            this.drive_bulk_jobs(org, act).await;
        });
    }

    /// Counts a step of job `id` (or, for a step that failed before it claimed one, the act's running or oldest
    /// queued job) that failed outside any one person, and stamps its heartbeat so the schedule loop waits a minute
    /// before the next try. Past [`MAX_FAILED_STEPS`] in a row the job fails, the people not reached left as they
    /// were. A job that ended meanwhile is left alone.
    ///
    /// # Errors
    /// The count's own write.
    pub async fn count_failed_step(
        &self,
        org: OrgId,
        act: BulkAct,
        id: Option<Uuid>,
    ) -> Result<(), HrError> {
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                // A step that failed before it claimed a job counts against the one it would have claimed.
                let failed: Option<(Uuid, i32)> = sqlx::query_as(
                    "UPDATE employee_bulk_jobs SET failed_steps = failed_steps + 1, heartbeat_at = now() \
                      WHERE org_id = $1 AND id = COALESCE($2, (SELECT id FROM employee_bulk_jobs \
                          WHERE org_id = $1 AND act = $3 AND state IN ('queued', 'running', 'stopping') \
                          ORDER BY state = 'queued', created_at LIMIT 1)) \
                        AND state IN ('queued', 'running', 'stopping') \
                     RETURNING id, failed_steps",
                )
                .bind(org.as_uuid())
                .bind(id)
                .bind(act.code())
                .fetch_optional(tx.as_mut())
                .await?;
                match failed {
                    Some((id, steps)) if steps >= MAX_FAILED_STEPS => {
                        let error = json!({
                            "code": "bulk_job_batch_failed",
                            "message": "the server failed on a batch several times; the people not reached were left as they were",
                        });
                        let (_, events) = end(tx, act, org, id, "failed", Some(error)).await?;
                        Ok(((), events))
                    }
                    _ => Ok(((), Vec::new())),
                }
            })
        })
        .await
    }

    /// The schedule loop's pass (any replica): every act with a job that has had no batch for
    /// [`STALE_AFTER_SECS`] (its driver died, or none was free at submit) gets a driver. Returns the drivers started.
    ///
    /// # Errors
    /// Only the tenant listing itself.
    pub async fn resume_bulk_jobs(&self) -> Result<usize, String> {
        let orgs: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM platform_list_organizations()")
            // rls-arming: ok platform_list_organizations() is the SECURITY DEFINER id-only tenant discovery; every per-org statement below runs under with_org_conn or with_audits
            .fetch_all(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
        let mut started = 0;
        for org_uuid in orgs {
            let org = OrgId::from_uuid(org_uuid);
            let acts = with_org_conn::<_, _, HrError>(&self.pool, org, move |tx| {
                Box::pin(async move {
                    Ok(sqlx::query_scalar::<_, String>(
                        "SELECT DISTINCT act FROM employee_bulk_jobs \
                          WHERE org_id = $1 AND state IN ('queued', 'running', 'stopping') \
                            AND heartbeat_at < now() - make_interval(secs => $2)",
                    )
                    .bind(org_uuid)
                    .bind(f64::from(STALE_AFTER_SECS))
                    .fetch_all(tx.as_mut())
                    .await?)
                })
            })
            .await;
            let acts = match acts {
                Ok(acts) => acts,
                Err(error) => {
                    tracing::warn!(org = %org, code = error.code, "stale bulk jobs could not be listed");
                    continue;
                }
            };
            // An act this binary does not know stays for one that does.
            for act in acts.iter().filter_map(|code| BulkAct::from_code(code)) {
                let Some(slot) = DriverSlot::take() else {
                    return Ok(started);
                };
                started += 1;
                let this = self.clone();
                tokio::spawn(async move {
                    let _slot = slot;
                    this.drive_bulk_jobs(org, act).await;
                });
            }
        }
        Ok(started)
    }
}

/// The next batch's size from how long this step took: a step past the target shrinks the batch in proportion, a
/// quick one lets it grow back by half, never past the act's measured size. A database slower than the one the act
/// was measured on still gets batches near the target.
pub(super) fn next_size(act: BulkAct, size: usize, took: Duration) -> usize {
    let took = u64::try_from(took.as_millis()).unwrap_or(u64::MAX).max(1);
    let target = u64::from(BATCH_TARGET_MS);
    let size = if took > target {
        usize::try_from(u64::try_from(size).unwrap_or(u64::MAX) * target / took).unwrap_or(1)
    } else {
        size + (size / 2).max(1)
    };
    size.clamp(1, act.batch_size())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::next_size;
    use crate::bulk_job::BulkAct;

    /// A batch that took four times the target is a quarter the size next; quick ones grow back to the measured size.
    #[test]
    fn a_slow_batch_shrinks_the_next_and_quick_ones_grow_it_back() {
        let act = BulkAct::SetupDelete;
        assert_eq!(next_size(act, 60, Duration::from_secs(20)), 15);
        assert_eq!(next_size(act, 15, Duration::from_secs(2)), 22);
        assert_eq!(
            next_size(act, 50, Duration::from_millis(10)),
            act.batch_size()
        );
        assert_eq!(next_size(act, 1, Duration::from_secs(60)), 1);
        assert_eq!(
            next_size(act, 1, Duration::from_millis(100)),
            2,
            "a batch of one grows back"
        );
    }
}
