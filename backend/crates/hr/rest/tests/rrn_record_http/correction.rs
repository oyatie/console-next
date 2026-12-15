// SPDX-License-Identifier: LicenseRef-Proprietary
//! Correcting a recorded number: the replaced one leaves only its mask and blind index in
//! history, a number another person holds now is refused, a number only history names is free,
//! and after go-live the correction needs its reason. The numbers are synthetic.
use super::*;

/// Two more synthetic numbers that pass the check digit.
const SECOND: &str = "9202022345673";
const THIRD: &str = "8503151234566";

async fn send(pool: &PgPool, f: &mut Fixture, id: Uuid, rrn: &str, extra: Value) -> Value {
    let mut b = body(pool, f, id).await;
    b["rrn"] = json!(rrn);
    for (key, value) in extra.as_object().into_iter().flatten() {
        b[key] = value.clone();
    }
    b
}

async fn setup(pool: &PgPool, f: &Fixture) {
    sqlx::query("INSERT INTO tenant_phase(org_id,phase) VALUES($1,'SETUP') ON CONFLICT(org_id) DO UPDATE SET phase='SETUP'")
        .bind(f.principal.org_id.as_uuid())
        .execute(pool)
        .await
        .unwrap();
}

async fn hmac(pool: &PgPool, id: Uuid) -> Vec<u8> {
    sqlx::query_scalar("SELECT rrn_hmac FROM employee_rrn WHERE employee_id=$1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_number_is_corrected_and_the_old_one_keeps_only_its_mask(pool: PgPool) {
    let mut f = fixture(&pool).await;
    setup(&pool, &f).await;
    let [id, other] = f.ids;
    let first = body(&pool, &mut f, id).await;
    assert_eq!(put(app(&f, true), id, first).await.0, StatusCode::CREATED);
    let theirs = send(&pool, &mut f, other, SECOND, json!({})).await;
    assert_eq!(
        put(app(&f, true), other, theirs).await.0,
        StatusCode::CREATED
    );
    let status = f.hr.rrn_status(f.principal.clone(), id).await.unwrap();
    assert_eq!(serde_json::to_value(status).unwrap()["can_correct"], true);
    let old = hmac(&pool, id).await;

    let taken = send(&pool, &mut f, id, SECOND, json!({"correct": true})).await;
    refusal(app(&f, true), id, taken, 409, "rrn_in_use").await;
    let same = send(&pool, &mut f, id, "9001011234567", json!({"correct": true})).await;
    refusal(app(&f, true), id, same, 422, "rrn_unchanged").await;
    let fixed = send(&pool, &mut f, id, THIRD, json!({"correct": true})).await;
    let (status, value) = put(app(&f, true), id, fixed).await;
    assert_eq!(status, StatusCode::CREATED, "{value}");
    assert_eq!(value["recorded"], true);
    assert_ne!(hmac(&pool, id).await, old);

    let history: Vec<(Vec<u8>, String, String, Uuid)> = sqlx::query_as(
        "SELECT rrn_hmac, masked, reason_code, replaced_by FROM employee_rrn_history WHERE employee_id=$1",
    )
    .bind(id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        history,
        [(
            old,
            "900101-1******".to_owned(),
            "SETUP_ENTRY".to_owned(),
            *f.principal.user_id.as_uuid()
        )]
    );
    // The number only history names now is free for the person it belongs to.
    let freed = send(
        &pool,
        &mut f,
        other,
        "9001011234567",
        json!({"correct": true}),
    )
    .await;
    assert_eq!(
        put(app(&f, true), other, freed).await.0,
        StatusCode::CREATED
    );
    let audit: Value = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE target_id=$1 AND action='employee.rrn_record' \
          ORDER BY occurred_at DESC LIMIT 1",
    )
    .bind(id.to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!audit.to_string().contains("234567") && !audit.to_string().contains("123456"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_correction_needs_its_reason(pool: PgPool) {
    let mut f = fixture(&pool).await;
    let id = f.ids[0];
    let first = body(&pool, &mut f, id).await;
    assert_eq!(put(app(&f, true), id, first).await.0, StatusCode::CREATED);
    let bare = send(&pool, &mut f, id, THIRD, json!({"correct": true})).await;
    let (status, _) = put(app(&f, true), id, bare).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let reasoned = json!({"correct": true, "reason_code": "TYPO", "note": "digits swapped"});
    let fixed = send(&pool, &mut f, id, THIRD, reasoned).await;
    assert_eq!(put(app(&f, true), id, fixed).await.0, StatusCode::CREATED);
    let kept: (String, Option<String>) =
        sqlx::query_as("SELECT reason_code, note FROM employee_rrn_history WHERE employee_id=$1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(kept, ("TYPO".into(), Some("digits swapped".into())));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_voided_persons_replaced_number_goes_with_their_personal_data(pool: PgPool) {
    let mut f = fixture(&pool).await;
    setup(&pool, &f).await;
    let id = f.ids[0];
    let first = body(&pool, &mut f, id).await;
    put(app(&f, true), id, first).await;
    let fixed = send(&pool, &mut f, id, THIRD, json!({"correct": true})).await;
    assert_eq!(put(app(&f, true), id, fixed).await.0, StatusCode::CREATED);
    // The setup delete, as the runtime role, destroys the person's personal data with the void.
    let at: time::OffsetDateTime =
        sqlx::query_scalar("SELECT updated_at FROM employees WHERE id=$1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let delete = serde_json::from_value(json!({
        "expected_updated_at": at.format(&time::format_description::well_known::Rfc3339).unwrap()
    }))
    .unwrap();
    f.hr.setup_delete_employee(f.principal.clone(), id, delete)
        .await
        .unwrap();
    let sealed: i64 = sqlx::query_scalar("SELECT count(*) FROM employee_rrn WHERE employee_id=$1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sealed, 0);
    let left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM employee_rrn_history WHERE employee_id=$1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(left, 0);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_correction_keeps_a_domestic_residence_holders_identity_type(pool: PgPool) {
    let mut f = fixture(&pool).await;
    setup(&pool, &f).await;
    let id = f.ids[0];
    let first = send(
        &pool,
        &mut f,
        id,
        "9001016000017",
        json!({"id_type": "DOMESTIC_RESIDENCE"}),
    )
    .await;
    assert_eq!(put(app(&f, true), id, first).await.0, StatusCode::CREATED);
    let fixed = send(&pool, &mut f, id, "8503155123450", json!({"correct": true})).await;
    assert_eq!(put(app(&f, true), id, fixed).await.0, StatusCode::CREATED);
    let kept: String = sqlx::query_scalar("SELECT id_type FROM employees WHERE id=$1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kept, "DOMESTIC_RESIDENCE");
}
