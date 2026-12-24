// SPDX-License-Identifier: LicenseRef-Proprietary
//! A press after the payroll lock is kept, says so, and its audit entry names the lock.
use super::write_access::grants;
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_press_under_a_payroll_lock_is_kept_and_names_the_lock(pool: PgPool) {
    let keys = keys();
    let actor = UserId::new();
    let employee = seed_linked_employee(&pool, actor, "MEMBER", "Late").await;
    grants::grant(&pool, OrgId::one(), actor, None).await;
    let app =
        build_router(app_state(runtime_role_pool(&pool).await, keys.public_pem.clone()).unwrap());
    let token = bearer(&pool, &keys, actor, "MEMBER").await;
    let press = |kind: &str, key: &str| json!({"kind":kind,"idempotency_key":key});
    let open = post(
        app.clone(),
        ME_PATH,
        &token,
        press("CLOCK_IN", "open-month"),
    )
    .await;
    assert_eq!(open.status, StatusCode::OK, "{}", open.json);
    assert_eq!(open.json.get("after_close"), None, "{}", open.json);

    let today = (OffsetDateTime::now_utc() + Duration::hours(9)).date();
    let lock: Uuid = sqlx::query_scalar(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, locked_by) \
         VALUES ($1, 'payroll', $2::date - 40, $2::date + 40, 'month close', $3) RETURNING id",
    )
    .bind(*OrgId::one().as_uuid())
    .bind(today)
    .bind(*actor.as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    // The second is the same press sent again.
    for duplicate in [false, true] {
        let kept = post(
            app.clone(),
            ME_PATH,
            &token,
            press("BUSINESS_TRIP", "locked-month"),
        )
        .await;
        assert_eq!(kept.status, StatusCode::OK, "{}", kept.json);
        assert_eq!(
            (&kept.json["after_close"], &kept.json["duplicate"]),
            (&json!(true), &json!(duplicate))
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
            ("BUSINESS_TRIP".to_owned(), Some(lock.to_string()))
        ]
    );
}
