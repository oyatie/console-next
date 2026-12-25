//! Planner statistics after a bulk apply (migration `hr_import_refresh_planner_statistics`).
//!
//! An apply adds hundreds or thousands of rows to the tables the as-of membership read joins;
//! reads planned on stale statistics can run for tens of seconds. Autovacuum may not help
//! for a long time: it analyzes a table only after 50 rows plus 10 % of it changed, so 2,000 new
//! people beside about 19,500 others or more wait for further changes. Best effort: a failed
//! refresh is counted and logged and never fails the import.

use console_kernel_core::OrgId;
use console_platform_db::with_org_conn;
use sqlx::PgPool;

use crate::HrError;

/// Rows an apply must add before the refresh runs: below this, the load cannot move the
/// statistics enough to change a plan.
pub(crate) const REFRESH_MIN_ROWS: usize = 100;

pub(crate) async fn refresh_after_apply(pool: &PgPool, org: OrgId, inserted: usize) {
    if inserted < REFRESH_MIN_ROWS {
        return;
    }
    let refreshed = with_org_conn::<_, _, HrError>(pool, org, |tx| {
        Box::pin(async move {
            // The import's answer waits for the refresh, and so does a migration that queues for
            // a table behind it: give up on a lock another session keeps. Two seconds, because
            // Postgres cancels an autovacuum that stands in the way only after one
            // (deadlock_timeout), and that vacuum starts again by itself. One against transaction
            // id wraparound is not cancelled: the refresh gives up behind it.
            sqlx::query("SET LOCAL lock_timeout = '2s'")
                .execute(tx.as_mut())
                .await?;
            sqlx::query("SELECT hr_refresh_import_statistics()")
                .execute(tx.as_mut())
                .await?;
            Ok(())
        })
    })
    .await;
    if let Err(error) = refreshed {
        metrics::counter!("hr_import_statistics_refresh_failures_total").increment(1);
        tracing::warn!(
            org = %org,
            code = error.code,
            inserted,
            "planner statistics refresh after an import apply failed"
        );
    }
}
