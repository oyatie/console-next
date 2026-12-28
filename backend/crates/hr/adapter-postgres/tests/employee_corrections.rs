#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! BW-18 corrections and identity resolution, run as the runtime role
//! `console_rt` (RLS armed, column grants as in production).

mod support;

use console_hr_adapter_postgres::corrections::SecondPersonContext;
use console_hr_adapter_postgres::corrections::identity::ResolveIdentityRequest;
use console_platform_test_support::soft_passkey::passkey_service;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use support::{World, create, decide, world};

const SECOND: SecondPersonContext = SecondPersonContext {
    other_eligible_holders: 1,
    routed: true,
    sole_holder_refuse: false,
};

async fn head(pool: &PgPool, id: Uuid) -> (String, Option<String>, OffsetDateTime, bool) {
    sqlx::query_as(
        "SELECT name, hire_date, updated_at, identity_review_required FROM employees WHERE id = $1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn patch(
    updated_at: OffsetDateTime,
    changes: Value,
) -> console_hr_adapter_postgres::corrections::CorrectEmployeeRequest {
    serde_json::from_value(json!({
        "expected_updated_at": updated_at.format(&Rfc3339).unwrap(),
        "changes": changes,
        "reason_code": "DATA_ENTRY_ERROR",
    }))
    .unwrap()
}

async fn ledger(pool: &PgPool, id: Uuid) -> Vec<(String, Value, Option<Uuid>, Uuid, bool)> {
    sqlx::query_as(
        "SELECT field, new_value, change_request_id, corrected_by, review_required \
         FROM employee_corrections WHERE employee_id = $1 ORDER BY created_at, field",
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn correct(
    w: &World,
    pool: &PgPool,
    changes: Value,
    holders: SecondPersonContext,
) -> Result<
    console_hr_adapter_postgres::corrections::CorrectionOutcome,
    console_hr_adapter_postgres::HrError,
> {
    let (_, _, updated_at, _) = head(pool, w.in_a).await;
    w.hr.correct_employee(
        w.hr(w.hr_one),
        &passkey_service(),
        w.in_a,
        patch(updated_at, changes),
        holders,
    )
    .await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_name_applies_at_once_and_a_stale_version_is_409(pool: PgPool) {
    let w = world(&pool).await;
    let (_, _, before, _) = head(&pool, w.in_a).await;
    let done = correct(&w, &pool, json!({"name": " 김정정 "}), SECOND)
        .await
        .unwrap();
    assert_eq!(
        (done.applied.clone(), done.pending_request.is_none()),
        (vec!["name".to_owned()], true)
    );
    let (name, _, after, _) = head(&pool, w.in_a).await;
    assert_eq!((name.as_str(), after == done.updated_at), ("김정정", true));
    assert!(after > before);
    assert_eq!(
        ledger(&pool, w.in_a).await,
        vec![("name".into(), json!("김정정"), None, w.hr_one, false)]
    );

    let err =
        w.hr.correct_employee(
            w.hr(w.hr_one),
            &passkey_service(),
            w.in_a,
            patch(before, json!({"name": "X"})),
            SECOND,
        )
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);

    // Branch admins file a change request instead.
    let err =
        w.hr.correct_employee(
            w.admin(w.admin_a, w.branch_a),
            &passkey_service(),
            w.in_a,
            patch(after, json!({"name": "X"})),
            SECOND,
        )
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::FORBIDDEN);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_hire_date_waits_for_a_second_person_who_applies_it(pool: PgPool) {
    let w = world(&pool).await;
    // A recorded hire date: a first recording would apply at once (MR-8).
    sqlx::query("UPDATE employees SET hire_date = '2024-01-01' WHERE id = $1")
        .bind(w.in_a)
        .execute(&pool)
        .await
        .unwrap();
    let done = correct(&w, &pool, json!({"hire_date": "2024-03-01"}), SECOND)
        .await
        .unwrap();
    let request = done.pending_request.expect("a pending PROFILE_CORRECTION");
    assert_eq!(
        (request.kind.as_str(), request.status.as_str()),
        ("PROFILE_CORRECTION", "OPEN")
    );
    assert!(done.applied.is_empty());
    assert_eq!(head(&pool, w.in_a).await.1.as_deref(), Some("2024-01-01"));

    let applied =
        w.hr.decide_change_request(w.hr(w.hr_two), request.id, decide("APPLY"), support::SECOND)
            .await
            .unwrap();
    assert_eq!(applied.status, "APPLIED");
    assert_eq!(head(&pool, w.in_a).await.1.as_deref(), Some("2024-03-01"));
    assert_eq!(
        ledger(&pool, w.in_a).await,
        vec![(
            "hire_date".into(),
            json!("2024-03-01"),
            Some(request.id),
            w.hr_two,
            false
        )]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn position_fails_closed_and_a_future_hire_date_is_invalid(pool: PgPool) {
    let w = world(&pool).await;
    let err = correct(&w, &pool, json!({ "position_id": "x" }), SECOND)
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);
    let err =
        w.hr.create_change_request(
            w.admin(w.admin_a, w.branch_a),
            create(
                "PROFILE_CORRECTION",
                "EMPLOYEE",
                w.in_a,
                json!({"changes": { "position_id": "x" }}),
            ),
        )
        .await
        .unwrap_err();
    assert_eq!(
        (err.status, err.code),
        (StatusCode::CONFLICT, "employee_correction_unavailable")
    );
    let err = correct(&w, &pool, json!({"hire_date": "2999-01-01"}), SECOND)
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
    // A request is filed only with values the second person can apply.
    let err =
        w.hr.create_change_request(
            w.admin(w.admin_a, w.branch_a),
            create(
                "PROFILE_CORRECTION",
                "EMPLOYEE",
                w.in_a,
                json!({"changes": { "hire_date": "2999-01-01" }}),
            ),
        )
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
}

fn resolve(body: Value) -> ResolveIdentityRequest {
    serde_json::from_value(body).unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn different_clears_review_and_same_needs_a_step_up(pool: PgPool) {
    let w = world(&pool).await;
    let passkeys = passkey_service();
    assert!(head(&pool, w.in_a).await.3);
    let err =
        w.hr.resolve_identity(
            w.hr(w.hr_one),
            &passkeys,
            w.in_a,
            resolve(
                json!({"verdict": "SAME", "keep_employee_id": w.in_b, "reason_code": "DUPLICATE"}),
            ),
            SECOND,
        )
        .await
        .unwrap_err();
    assert_eq!(
        (err.status, err.code),
        (StatusCode::UNAUTHORIZED, "step_up_required")
    );

    let done =
        w.hr.resolve_identity(
            w.hr(w.hr_one),
            &passkeys,
            w.in_a,
            resolve(json!({"verdict": "DIFFERENT", "reason_code": "VERIFIED_DIFFERENT"})),
            SECOND,
        )
        .await
        .unwrap();
    assert_eq!(
        (done.verdict, done.merged_into_employee_id),
        ("DIFFERENT", None)
    );
    assert!(!head(&pool, w.in_a).await.3);
    let err =
        w.hr.resolve_identity(
            w.hr(w.hr_one),
            &passkeys,
            w.in_a,
            resolve(json!({"verdict": "DIFFERENT", "reason_code": "VERIFIED_DIFFERENT"})),
            SECOND,
        )
        .await
        .unwrap_err();
    assert_eq!(
        (err.status, err.code),
        (StatusCode::CONFLICT, "identity_review_not_required")
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_hand_filed_merge_without_the_requesters_step_up_never_applies(pool: PgPool) {
    let w = world(&pool).await;
    let forged =
        w.hr.create_change_request(
            w.hr(w.hr_one),
            create(
                "IDENTITY_REVIEW",
                "EMPLOYEE",
                w.in_a,
                json!({"verdict": "SAME", "keep_employee_id": w.in_b, "step_up_assertion_id": Uuid::new_v4()}),
            ),
        )
        .await
        .unwrap();
    let err =
        w.hr.decide_change_request(w.hr(w.hr_two), forged.id, decide("APPLY"), support::SECOND)
            .await
            .unwrap_err();
    assert_eq!(
        (err.status, err.code),
        (StatusCode::CONFLICT, "identity_merge_step_up_missing")
    );
    assert!(head(&pool, w.in_a).await.3);
}

/// An employment type is changed, never taken away: only the undo of an import empties one.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn nobody_empties_an_employment_type(pool: PgPool) {
    let w = world(&pool).await;
    (correct(&w, &pool, json!({"employment_type": "REGULAR"}), SECOND).await).unwrap();
    for empty in [Value::Null, json!(""), json!("  ")] {
        let changes = json!({"employment_type": empty});
        let direct = correct(&w, &pool, changes.clone(), SECOND).await;
        let filed = json!({"changes": changes});
        let filed = create("PROFILE_CORRECTION", "EMPLOYEE", w.in_a, filed);
        let filed = (w
            .hr
            .create_change_request(w.admin(w.admin_a, w.branch_a), filed))
        .await;
        for status in [direct.unwrap_err().status, filed.unwrap_err().status] {
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{empty:?}");
        }
    }
    let kept: Option<String> = sqlx::query_scalar(
        "SELECT employment_type FROM employee_employment_profiles WHERE employee_id = $1",
    )
    .bind(w.in_a)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(kept.as_deref(), Some("REGULAR"));
}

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
