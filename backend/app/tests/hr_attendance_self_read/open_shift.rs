// SPDX-License-Identifier: LicenseRef-Proprietary
//! A clock-in nobody closed is named, is not closed a day late, and does not keep the next one out.
use super::write_access::grants;
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_forgotten_clock_out_is_named_and_the_next_shift_can_be_clocked_in(pool: PgPool) {
    let keys = keys();
    let actor = UserId::new();
    let employee = seed_linked_employee(&pool, actor, "MEMBER", "Forgot").await;
    grants::grant(&pool, OrgId::one(), actor, None).await;
    let app =
        build_router(app_state(runtime_role_pool(&pool).await, keys.public_pem.clone()).unwrap());
    let token = bearer(&pool, &keys, actor, "MEMBER").await;
    sqlx::query("INSERT INTO tenant_setting_overrides(org_id,key,value,effective_from,set_by,reason_code) VALUES ($1,'attendance.console_clock_out','true',now(),$2,'TEST')")
        .bind(*OrgId::one().as_uuid())
        .bind(*actor.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let punch = |key: &str| json!({"kind":"CLOCK_IN","idempotency_key":key});
    assert_eq!(
        get(app.clone(), ME_PATH, &token).await.json["open_shift"],
        Value::Null
    );
    account_link::seed_record(&pool, actor, employee).await;
    let today = (OffsetDateTime::now_utc() + Duration::hours(9)).date();
    let yesterday = (today - Duration::days(1)).to_string();
    move_to(&pool, employee, &yesterday).await;
    assert_eq!(
        get(app.clone(), ME_PATH, &token).await.json["open_shift"],
        json!({"work_date": yesterday, "missing_out": true, "next": "CLOCK_IN"})
    );
    // A page still open since yesterday offers the clock-out: taken unasked, it would make yesterday a day and a night long.
    let late = json!({"kind":"CLOCK_OUT","idempotency_key":"a-day-late"});
    let late = post(app.clone(), ME_PATH, &token, late).await;
    assert_eq!(late.status, StatusCode::CONFLICT, "{}", late.json);
    assert_eq!(late.json["error"]["code"], "attendance.refuse.long_shift");
    assert_eq!(get(app.clone(), ME_PATH, &token).await.json["total"], 1);
    let written = post(app.clone(), ME_PATH, &token, punch("the-next-day")).await;
    assert_eq!(written.status, StatusCode::OK, "{}", written.json);
    assert_eq!(
        get(app.clone(), ME_PATH, &token).await.json["open_shift"],
        json!({"work_date": today.to_string(), "missing_out": false, "next": "CLOCK_OUT"})
    );
    let twice = post(app.clone(), ME_PATH, &token, punch("while-at-work")).await;
    assert_eq!(twice.status, StatusCode::CONFLICT, "{}", twice.json);
    assert_eq!(
        twice.json["error"]["code"],
        "attendance.refuse.already_clocked_in"
    );
    // Out in the ordinary way, and out again with nothing left open.
    let out =
        |key: &str| json!({"kind":"CLOCK_OUT","idempotency_key":key,"long_span_confirmed":true});
    let left = post(app.clone(), ME_PATH, &token, out("home")).await;
    assert_eq!(left.status, StatusCode::OK, "{}", left.json);
    let none = post(app.clone(), ME_PATH, &token, out("home-twice")).await;
    assert_eq!(
        none.json["error"]["code"],
        "attendance.refuse.no_open_shift"
    );

    // Really at work since yesterday: saying so is all it takes, and the leaving time is kept.
    let night = UserId::new();
    let employee = seed_linked_employee(&pool, night, "MEMBER", "Night").await;
    grants::grant(&pool, OrgId::one(), night, None).await;
    let token = bearer(&pool, &keys, night, "MEMBER").await;
    account_link::seed_record(&pool, night, employee).await;
    move_to(&pool, employee, &yesterday).await;
    let left = post(app.clone(), ME_PATH, &token, out("leaving-only-now")).await;
    assert_eq!(left.status, StatusCode::OK, "{}", left.json);
    let read = get(app, ME_PATH, &token).await.json;
    assert_eq!(
        (&read["total"], &read["open_shift"]),
        (&json!(2), &Value::Null)
    );
}

/// Clocked in at eight on `date`, a day no schedule covers.
async fn move_to(pool: &PgPool, employee: Uuid, date: &str) {
    let moved = "UPDATE employee_attendance_records SET occurred_at=($1||' 08:00+09')::timestamptz, work_date=$1::date WHERE employee_id=$2";
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role=replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(moved)
        .bind(date)
        .bind(employee)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}
