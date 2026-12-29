// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a closed month reads of the clock events stored since. People and times are synthetic.
#![allow(clippy::unwrap_used)]

use console_platform_test_support::{runtime_role_pool, seed_org_and_super_admin};
use serde_json::Value;
use sqlx::PgPool;
use time::macros::date;
use uuid::Uuid;

use super::LEFT_SQL;

/// The clock events that a plan's scans gave or threw away in all their passes.
fn events_read(node: &Value) -> f64 {
    let count = |key: &str| node[key].as_f64().unwrap_or(0.0);
    let here = f64::from(node["Relation Name"] == "employee_attendance_records")
        * (count("Actual Rows") + count("Rows Removed by Filter"))
        * count("Actual Loops");
    let below = node["Plans"].as_array().into_iter().flatten();
    here + below.map(events_read).sum::<f64>()
}

/// Asked as the application asks, under row security: as the owner of the tables every plan is right.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_closed_month_reads_its_own_days_and_not_all_that_was_stored_since(owner: PgPool) {
    let org = Uuid::new_v4();
    let admin = seed_org_and_super_admin(&owner, org, "Synthetic").await;
    // Ten people clock in and out on each day of a year whose first month was closed at its end.
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO employees (org_id, name, company, employment_status, hire_date, source_filename, source_sheet, source_row, source_key) \
           SELECT '{org}', 'Synthetic ' || n, 'x', 'ACTIVE', '2025-01-01', 'f', 's', n, 'k' || n FROM generate_series(1, 10) n; \
         INSERT INTO employee_attendance_records (org_id, employee_id, actor_user_id, kind, occurred_at, work_date, state_after, idempotency_key, created_at) \
           SELECT e.org_id, e.id, '{admin}', k.kind, d + k.at, (d AT TIME ZONE 'Asia/Seoul')::date, k.state, gen_random_uuid()::text, d + k.at \
           FROM employees e, generate_series(timestamptz '2025-01-01 00:00+09', '2025-12-31 00:00+09', '1 day') d, \
             (VALUES ('CLOCK_IN', interval '9 hours', 'CLOCKED_IN'), ('CLOCK_OUT', interval '18 hours', 'OFF_DUTY')) k(kind, at, state) \
           WHERE e.org_id = '{org}'; \
         INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, locked_by, locked_at) \
           VALUES ('{org}', 'payroll', '2025-01-01', '2025-01-31', 'attendance close 2025-01', '{admin}', '2025-02-01 00:00+09'); \
         ANALYZE employee_attendance_records"
    )))
    .execute(&owner)
    .await
    .unwrap();
    let mut tx = runtime_role_pool(&owner).await.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let explained = format!("EXPLAIN (ANALYZE, TIMING OFF, FORMAT JSON) {LEFT_SQL}");
    let plan: Value = sqlx::query_scalar(sqlx::AssertSqlSafe(explained))
        .bind(org)
        .bind(date!(2025 - 01 - 01))
        .bind(date!(2025 - 01 - 31))
        .fetch_one(tx.as_mut())
        .await
        .unwrap();
    let (read, stored) = (events_read(&plan[0]["Plan"]), 10.0 * 365.0 * 2.0);
    // Of January and the first of February, by the parts of the statement that look at a day.
    assert!(
        0.0 < read && read <= 4.0 * 10.0 * 32.0 * 2.0,
        "{read} of {stored} events read: {plan:#}"
    );
}
