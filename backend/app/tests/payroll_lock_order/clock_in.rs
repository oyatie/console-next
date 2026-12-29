// SPDX-License-Identifier: LicenseRef-Proprietary
//! A clock-in of the month that is being closed: it is taken while the close judges the days, and refused as one of a
//! closed month afterwards.
use super::hr_change::world;
use super::*;

const ME: &str = "/api/v1/hr/attendance-records/me";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_clock_in_is_taken_while_its_month_is_judged(pool: PgPool) {
    let w = world(pool.clone()).await;
    let org = OrgId::from_uuid(w.t.org);
    attendance_grants::grant(&pool, org, w.t.checker.user, None).await;
    let today = http::today_kst();
    // They start today, so no day of this month owes a record yet.
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "BEGIN; SET LOCAL session_replication_role = replica; \
         UPDATE employees SET hire_date = '{today}', hire_on = '{today}' WHERE id = '{0}'; \
         UPDATE employment_assignments SET valid_from = '{today}' WHERE employee_id = '{0}'; \
         INSERT INTO tenant_setting_overrides (org_id, key, value, effective_from, set_by, reason_code) \
           VALUES ('{1}', 'attendance.console_clock_out', 'true', now(), '{2}', 'TEST'); COMMIT",
        w.person,
        w.t.org,
        w.t.clerk.user
    )))
    .execute(&pool)
    .await
    .unwrap();
    let judging =
        w.t.holding("LOCK TABLE attendance_entries IN ACCESS EXCLUSIVE MODE")
            .await;
    let close = json!({"month":&today[..7],"attest":true});
    let close =
        w.t.clerk
            .call("POST", "/api/v1/attendance/closes", Some(close));
    let punch = |kind: &str| Some(json!({"kind":kind,"idempotency_key":kind}));
    let clock_in = w.t.checker.call("POST", ME, punch("CLOCK_IN"));
    let beside = overlap(&pool, judging, close, clock_in).await;
    assert!(beside.overlapped, "the close was judging");
    assert!(beside.meanwhile, "the clock-in waited for the close");
    ok(beside.second);
    assert_eq!(beside.first.0, StatusCode::CREATED, "{}", beside.first.1);
    let (status, body) = w.t.checker.call("POST", ME, punch("CLOCK_OUT")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "period_locked", "{body}");
    let days: Vec<String> = sqlx::query_scalar(
        "SELECT kind || ' ' || work_date FROM employee_attendance_records WHERE employee_id = $1",
    )
    .bind(w.person)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(days, [format!("CLOCK_IN {today}")]);
}
