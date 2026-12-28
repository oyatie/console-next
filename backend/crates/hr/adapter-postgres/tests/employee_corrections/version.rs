// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whoever changes a record moves its version, with the ledger row of the same moment.
use super::*;

/// Every change of an employee's own, and the version and ledger row it leaves: at that moment the record
/// reads as changed, so what HR typed before it is refused instead of written over it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_employees_own_change_is_not_overwritten_by_what_hr_had_open(pool: PgPool) {
    let w = world(&pool).await;
    let me: Uuid = sqlx::query_scalar(
        "INSERT INTO users (display_name, roles, is_active, org_id, employee_id) \
         VALUES ('Me', ARRAY['MEMBER'], true, $1, $2) RETURNING id",
    )
    .bind(w.org)
    .bind(w.in_a)
    .fetch_one(&pool)
    .await
    .unwrap();
    for (field, own) in [
        ("phone", json!("010-0000-7503")),
        (
            "emergency_contacts",
            json!([{"name": "Kin", "relation": "PARENT", "phone": "010-0000-7504", "contact_notified": true}]),
        ),
    ] {
        let (_, _, opened, _) = head(&pool, w.in_a).await;
        let body = serde_json::from_value(json!({ field: own })).unwrap();
        w.hr.update_me_profile(w.hr(me), body, None).await.unwrap();
        let err =
            w.hr.correct_employee(
                w.hr(w.hr_one),
                &passkey_service(),
                w.in_a,
                patch(opened, json!({ "phone": "010-0000-7403" })),
                SECOND,
            )
            .await
            .unwrap_err();
        assert_eq!(
            (err.status, err.code),
            (StatusCode::CONFLICT, "conflict"),
            "{field}"
        );
        assert!(
            told_at_the_version(&pool, w.in_a, field, me).await,
            "{field}"
        );
    }
}

/// Whether the record's version is the time of the ledger row of this field by this author.
async fn told_at_the_version(pool: &PgPool, employee: Uuid, field: &str, by: Uuid) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM employee_corrections c JOIN employees e ON e.id = c.employee_id \
         WHERE e.id = $1 AND c.field = $2 AND c.corrected_by = $3 AND c.created_at = e.updated_at)",
    )
    .bind(employee)
    .bind(field)
    .bind(by)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// One person with two employment records: their name, birth date and phone are written onto both.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_fact_of_the_person_moves_their_other_record_too_and_is_in_its_history(pool: PgPool) {
    let w = world(&pool).await;
    let person: Uuid = sqlx::query_scalar("SELECT console_bind_employee_person($1, $2)")
        .bind(w.org)
        .bind(w.in_a)
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employee_person_bindings (org_id, employee_id, person_id, payload_digest, origin) \
         VALUES ($1, $2, $3, digest('same', 'sha256'), 'binding')",
    )
    .bind(w.org)
    .bind(w.in_b)
    .bind(person)
    .execute(&pool)
    .await
    .unwrap();
    for (field, value) in [
        ("name", json!("Lee")),
        ("phone", json!("010-0000-7503")),
        ("birth_date", json!("1990-01-02")),
    ] {
        let (_, _, opened, _) = head(&pool, w.in_b).await;
        (correct(&w, &pool, json!({ field: value }), SECOND).await).unwrap();
        assert!(
            told_at_the_version(&pool, w.in_b, field, w.hr_one).await,
            "{field}"
        );
        let err =
            w.hr.correct_employee(
                w.hr(w.hr_one),
                &passkey_service(),
                w.in_b,
                patch(opened, json!({ field: value })),
                SECOND,
            )
            .await
            .unwrap_err();
        assert_eq!(err.status, StatusCode::CONFLICT, "{field}");
    }
    // A field of the employment is this record's alone.
    let (_, _, before, _) = head(&pool, w.in_b).await;
    (correct(
        &w,
        &pool,
        json!({ "work_email": "one@example.com" }),
        SECOND,
    )
    .await)
        .unwrap();
    assert_eq!(head(&pool, w.in_b).await.2, before);
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM employee_corrections WHERE employee_id = $1")
            .bind(w.in_b)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(rows, 3);
}
