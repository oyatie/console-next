// SPDX-License-Identifier: LicenseRef-Proprietary
//! Days clocked after the month was closed: the run asks about them, and one press confirms those
//! that need no amount any more.
use super::declared_day::{june_run, typed_june};
use super::*;

async fn worked(pool: &PgPool, w: &attendance::World, day: u8, from: u8, to: u8) {
    for (kind, state, hour) in [
        ("CLOCK_IN", "CLOCKED_IN", from),
        ("CLOCK_OUT", "OFF_DUTY", to),
    ] {
        let sql = format!(
            "INSERT INTO employee_attendance_records (org_id, employee_id, actor_user_id, kind, occurred_at, work_date, \
               state_after, idempotency_key) VALUES ('{}', '{}', '{}', '{kind}', '2026-06-{day} {hour:02}:00+09', \
               '2026-06-{day}', '{state}', gen_random_uuid()::text)",
            w.org, w.people[0], w.admin
        );
        attendance::seed(pool, sql).await;
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_asks_about_days_clocked_after_the_close_and_one_press_confirms_them(pool: PgPool) {
    seed_org(&pool, OrgId::one()).await;
    let w = attendance::world(pool.clone()).await;
    typed_june(&w, &[(date!(2026 - 06 - 02), "9-18")]).await;
    worked(&pool, &w, 26, 9, 18).await;
    let (rt, keys, token, root) = june_run(&pool, &w).await;
    let lock = "UPDATE period_locks SET locked_at = '2026-06-25T09:00:00Z'";
    attendance::seed(&pool, lock.to_owned()).await;
    let call = async |method: &str, path: &str, body: Option<Value>| {
        send(&rt, &keys, method, &format!("{root}/{path}"), &token, body).await
    };
    let questions = async || {
        let (status, page) = call("GET", "exceptions", None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        let items = page["items"].as_array().unwrap().iter();
        let asked: Vec<_> = items
            .filter(|e| e["kind"] == "RETRO_ADJUSTMENT")
            .map(|e| (e["status"].clone(), e["detail"]["late_clock_days"].clone()))
            .collect();
        (asked, page["confirm_all"].clone())
    };
    let calculated = call("POST", "calculate", None).await;
    assert_eq!(calculated.0, StatusCode::OK, "{}", calculated.1);
    let friday = json!({"work_date":"2026-06-26","in_minutes":540,"out_minutes":1080,"owed":false});
    let open = json!("OPEN");
    // Nobody knows how the person is paid, so the day may be owed.
    assert_eq!(
        questions().await,
        (vec![(open.clone(), json!([friday]))], json!([]))
    );
    let contract = format!(
        "INSERT INTO employee_contracts (org_id, employee_id, command_id, kind, start_date, wage_won, pay_unit, \
           weekly_minutes, created_by) VALUES ('{}', '{}', gen_random_uuid(), 'OPEN_ENDED', '2026-01-01', 3000000, 'MONTHLY', 2400, '{}')",
        w.org, w.people[0], w.admin
    );
    attendance::seed(&pool, contract).await;
    let shown = |days, won| json!({"kind":"RETRO_ADJUSTMENT","people":1,"days":days,"won":won});
    assert_eq!(questions().await.1, json!([shown(1, 0)]));

    worked(&pool, &w, 29, 9, 20).await;
    let recalculated = call("POST", "calculate", None).await;
    assert_eq!(recalculated.0, StatusCode::OK, "{}", recalculated.1);
    let monday = json!({"work_date":"2026-06-29","in_minutes":540,"out_minutes":1200,"owed":true});
    assert_eq!(
        questions().await,
        (vec![(open, json!([friday, monday]))], json!([])),
        "two hours past the schedule with no amount"
    );
    let submitted = call("POST", "submit", None).await;
    assert_eq!(submitted.0, StatusCode::CONFLICT, "{}", submitted.1);

    let paid = format!(
        "INSERT INTO payroll_retro_adjustments (org_id,run_id,employee_id,adjustment_kind,source_period,reason, \
           delta_base_won,delta_overtime_won,delta_other_taxable_won,delta_nontaxable_won,created_by) \
         VALUES ('{}','{}','{}','RETRO','2026-06','Two hours on the 29th',0,50000,0,0,'{}')",
        w.org,
        root.rsplit('/').next().unwrap(),
        w.people[0],
        w.admin
    );
    attendance::seed(&pool, paid).await;
    assert_eq!(questions().await.1, json!([shown(2, 50000)]));
    let stale = call("POST", "exceptions/confirm", Some(shown(1, 0))).await;
    assert_eq!(stale.0, StatusCode::CONFLICT, "{}", stale.1);
    assert_eq!(stale.1["error"]["code"], "stale_version");
    let confirmed = call("POST", "exceptions/confirm", Some(shown(2, 50000))).await;
    assert_eq!(confirmed, (StatusCode::OK, json!({"confirmed":1})));
    let settled: Value = sqlx::query_scalar(
        "SELECT after_snap->'settled' FROM audit_events WHERE action = 'payroll_run.exceptions_confirm'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(settled, shown(2, 50000));
    // The same days are not asked about again.
    let recalculated = call("POST", "calculate", None).await;
    assert_eq!(recalculated.0, StatusCode::OK, "{}", recalculated.1);
    let answered = vec![(json!("CONFIRMED"), json!([friday, monday]))];
    assert_eq!(questions().await, (answered, json!([])));
}
