//! Planner statistics after writes that grow the employee tables (migration
//! `hr_import_refresh_planner_statistics`).
//!
//! An apply adds hundreds or thousands of rows to the tables the as-of membership read joins;
//! reads planned before autovacuum's next analyze can run for tens of seconds on stale
//! statistics. Creates one at a time reach the same state: until an analyze sees a tenant's
//! rows, its share of `employees` is estimated at about one row, and the action inbox's setup,
//! placement and filing reads re-scan the whole tenant once per person. Best effort: a failed
//! refresh is logged and never fails the write.

use console_kernel_core::OrgId;
use console_platform_db::with_org_conn;
use sqlx::PgPool;

use crate::HrError;

/// Rows an apply must add before the refresh runs: below this, the load cannot move the
/// statistics enough to change a plan, and autovacuum keeps up.
pub(crate) const REFRESH_MIN_ROWS: usize = 100;

pub(crate) async fn refresh_after_apply(pool: &PgPool, org: OrgId, inserted: usize) {
    if inserted < REFRESH_MIN_ROWS {
        return;
    }
    let refreshed = with_org_conn::<_, _, HrError>(pool, org, |tx| {
        Box::pin(async move {
            sqlx::query("SELECT hr_refresh_import_statistics()")
                .execute(tx.as_mut())
                .await?;
            Ok(())
        })
    })
    .await;
    if let Err(error) = refreshed {
        tracing::warn!(
            code = error.code,
            inserted,
            "planner statistics refresh after an import apply failed"
        );
    }
}

/// After a single create, autovacuum's own analyze rule for `employees`, applied now rather than
/// at its next pass, which lands at no fixed time. Below the rule nothing runs.
pub(crate) async fn refresh_when_stale(pool: &PgPool, org: OrgId) {
    let refreshed = with_org_conn::<_, _, HrError>(pool, org, |tx| {
        Box::pin(async move {
            sqlx::query(
                "SELECT hr_refresh_import_statistics() \
                 FROM pg_stat_user_tables s JOIN pg_class c ON c.oid = s.relid \
                 WHERE s.relid = 'public.employees'::regclass \
                 AND s.n_mod_since_analyze > current_setting('autovacuum_analyze_threshold')::float8 \
                 + current_setting('autovacuum_analyze_scale_factor')::float8 * greatest(c.reltuples, 0)",
            )
            .execute(tx.as_mut())
            .await?;
            Ok(())
        })
    })
    .await;
    if let Err(error) = refreshed {
        tracing::warn!(
            code = error.code,
            "planner statistics refresh after an employee create failed"
        );
    }
}
