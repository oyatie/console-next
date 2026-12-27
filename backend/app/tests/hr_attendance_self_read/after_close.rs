// SPDX-License-Identifier: LicenseRef-Proprietary
//! A press under a payroll lock: kept while its release is on, with an answer that promises HR's
//! mark only where there is one and an audit entry that names the lock; refused while it is off.
use super::write_access::grants;
use super::*;

/// Somebody who clocks in before their month is locked, with the lock and what presses for them.
async fn locked_month(pool: &PgPool, toggles: &str) -> (Uuid, Uuid, axum::Router, String) {
    let keys = keys();
    let actor = UserId::new();
    let employee = seed_linked_employee(pool, actor, "MEMBER", "Late").await;
    grants::grant(pool, OrgId::one(), actor, None).await;
    let rt = runtime_role_pool(pool).await;
    let app = build_router(app_state_released(rt, keys.public_pem.clone(), toggles).unwrap());
    let token = bearer(pool, &keys, actor, "MEMBER").await;
    let open = press(&app, &token, "CLOCK_IN", "open-month").await;
    assert_eq!(open.status, StatusCode::OK, "{}", open.json);
    assert_eq!(open.json.get("waits_for_hr"), None, "{}", open.json);
    sqlx::query("INSERT INTO tenant_setting_overrides(org_id,key,value,effective_from,set_by,reason_code) VALUES ($1,'attendance.console_clock_out','true',now(),$2,'TEST')")
        .bind(*OrgId::one().as_uuid())
        .bind(*actor.as_uuid())
        .execute(pool)
        .await
        .unwrap();
    let lock = sqlx::query_scalar(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, locked_by) \
         VALUES ($1, 'payroll', CURRENT_DATE - 40, CURRENT_DATE + 40, 'month close', $2) RETURNING id",
    )
    .bind(*OrgId::one().as_uuid())
    .bind(*actor.as_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    (employee, lock, app, token)
}

async fn press(app: &axum::Router, token: &str, kind: &str, key: &str) -> JsonResponse {
    let body = json!({"kind":kind,"idempotency_key":key});
    post(app.clone(), ME_PATH, token, body).await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_press_under_a_payroll_lock_is_kept_and_names_the_lock(pool: PgPool) {
    let (employee, lock, app, token) = locked_month(&pool, "attendance-self-clock").await;
    // Placed nowhere, they are on no month of HR's.
    let unseen = press(&app, &token, "BUSINESS_TRIP", "locked-month").await;
    assert_eq!(unseen.status, StatusCode::OK, "{}", unseen.json);
    assert_eq!(unseen.json.get("waits_for_hr"), None, "{}", unseen.json);
    sqlx::query("INSERT INTO employment_assignments (org_id,employee_id,valid_from,cause,command_id) VALUES ($1,$2,'2020-01-01','MIGRATION_UNMAPPED',gen_random_uuid())")
        .bind(*OrgId::one().as_uuid())
        .bind(employee)
        .execute(&pool)
        .await
        .unwrap();
    let again = press(&app, &token, "BUSINESS_TRIP", "locked-month").await;
    assert_eq!(again.json["duplicate"], true, "{}", again.json);
    assert_eq!(again.json.get("waits_for_hr"), None, "still at work");
    for duplicate in [false, true] {
        let left = press(&app, &token, "CLOCK_OUT", "locked-month-out").await;
        assert_eq!(
            (&left.json["waits_for_hr"], &left.json["duplicate"]),
            (&json!(true), &json!(duplicate)),
            "{}",
            left.json
        );
    }
    let stored: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT r.kind, a.after_snap->>'period_lock_id' FROM employee_attendance_records r \
         JOIN payroll_attendance_material_refs m ON m.attendance_record_id = r.id \
         JOIN audit_events a ON a.action = 'employee_attendance.record' AND a.target_id = r.id::text \
         WHERE r.employee_id = $1 ORDER BY r.occurred_at",
    )
    .bind(employee)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        stored,
        [
            ("CLOCK_IN".to_owned(), None),
            ("BUSINESS_TRIP".to_owned(), Some(lock.to_string())),
            ("CLOCK_OUT".to_owned(), Some(lock.to_string()))
        ]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn without_its_release_a_press_under_a_payroll_lock_is_refused(pool: PgPool) {
    let (employee, _, app, token) = locked_month(&pool, "").await;
    let refused = press(&app, &token, "BUSINESS_TRIP", "locked-month").await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.json);
    assert_eq!(refused.json["error"]["code"], "period_locked");
    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM employee_attendance_records WHERE employee_id=$1")
            .bind(employee)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, 1);
}

/// Somebody with access to attendance and the employee list, not to payroll, reads which pay
/// group's lock left a day out, but not the name of a group whose pay has its own access.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_pay_group_with_its_own_access_is_not_named_to_a_reader_of_attendance(pool: PgPool) {
    let (employee, lock, app, token) = locked_month(&pool, "attendance-self-clock").await;
    sqlx::query("INSERT INTO access_role_lines (org_id,role_id,version,domain,levels) SELECT org_id,role_id,version,'hr_basic',ARRAY['view'] FROM access_role_lines WHERE domain='attendance'")
        .execute(&pool)
        .await
        .unwrap();
    let placed = "WITH entity AS (INSERT INTO legal_entities (org_id, id, needs_confirmation, created_change_mode) \
           VALUES ($1, gen_random_uuid(), true, 'MIGRATION') RETURNING org_id, id), \
         placed AS (INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, valid_from, cause, command_id) \
           SELECT org_id, $2, id, '2020-01-01', 'MIGRATION_UNMAPPED', gen_random_uuid() FROM entity) \
         INSERT INTO pay_groups (org_id, id, legal_entity_id, name, pay_date_rule, base_period, variable_period, \
           proration, channel, sensitive) \
         SELECT org_id, gen_random_uuid(), id, 'Executive pay', \
           '{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}', \
           '{\"start_day\":\"FIRST\",\"month_offset\":0}', '{\"start_day\":\"FIRST\",\"month_offset\":0}', \
           'CALENDAR_DAYS', 'ATTESTATION_ONLY', false FROM entity RETURNING id";
    let group: Uuid = sqlx::query_scalar(placed)
        .bind(*OrgId::one().as_uuid())
        .bind(employee)
        .fetch_one(&pool)
        .await
        .unwrap();
    let of_the_group = "WITH released AS (UPDATE period_locks SET unlocked_at = now(), unlock_reason = 'one group only' \
           WHERE id = $1 RETURNING *) \
         INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, locked_by, pay_group_id) \
         SELECT org_id, domain, period_start, period_end, reason, locked_by, $2 FROM released";
    sqlx::query(of_the_group)
        .bind(lock)
        .bind(group)
        .execute(&pool)
        .await
        .unwrap();
    let left = press(&app, &token, "CLOCK_OUT", "left-after-the-lock").await;
    assert_eq!(left.json["waits_for_hr"], true, "{}", left.json);
    let month: String =
        sqlx::query_scalar("SELECT to_char(now() AT TIME ZONE 'Asia/Seoul', 'YYYY-MM')")
            .fetch_one(&pool)
            .await
            .unwrap();
    let uri = format!("/api/v1/attendance/month?month={month}");
    for (sensitive, names) in [(false, json!(["Executive pay"])), (true, json!([]))] {
        sqlx::query("UPDATE pay_groups SET sensitive = $1")
            .bind(sensitive)
            .execute(&pool)
            .await
            .unwrap();
        let read = get(app.clone(), &uri, &token).await;
        assert_eq!(read.status, StatusCode::OK, "{}", read.json);
        let lock = &read.json["summary"]["clock_difference_payroll_lock"];
        let expected = json!({"whole_month": false, "pay_groups": names});
        assert_eq!(lock, &expected, "{}", read.json);
        assert_eq!(read.json.to_string().contains("Executive"), !sensitive);
    }
}
