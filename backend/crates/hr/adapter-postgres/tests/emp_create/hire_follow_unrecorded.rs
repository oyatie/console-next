// SPDX-License-Identifier: LicenseRef-Proprietary
//! A record made before anyone said when the person was hired: no enrolment is due from the day the
//! record was made, and recording the hire date brings them in under it.

use console_hr_adapter_postgres::cases::CaseItem;
use console_hr_adapter_postgres::clock::today_kst;
use console_platform_test_support::soft_passkey::passkey_service;
use serde_json::json;
use sqlx::PgPool;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::fixture::{Fixture, fixture};
use super::hire_follow::{SECOND, acquisitions, operate};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn enrolments_wait_for_the_hire_date_and_take_it(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    operate(&f, &pool).await;
    let mut body = f.body("hire-unrecorded", "REGULAR");
    body.hire_date = None;
    let created = f.create(body).await.unwrap();
    let employee = created.employee_id();
    assert!(
        acquisitions(&f, &pool, employee).await.is_empty(),
        "no enrolment is due from a day nobody gave"
    );
    for step in enrolment_steps(&f, employee).await {
        assert_eq!(step.due_disposition, "UNKNOWN", "{step:?}");
        assert_eq!(
            (&step.opens_on, &step.due_date, step.filing_obligation_id),
            (&None, &None, None),
            "the card neither dates the step nor links to a list without it"
        );
        assert_eq!(step.completion_rule_ref, None, "nor is it done by hand");
    }

    let hired = (today_kst() - Duration::days(5)).to_string();
    let updated_at: OffsetDateTime =
        sqlx::query_scalar("SELECT updated_at FROM employees WHERE id = $1")
            .bind(employee)
            .fetch_one(&pool)
            .await
            .unwrap();
    let body = serde_json::from_value(json!({
        "expected_updated_at": updated_at.format(&Rfc3339).unwrap(),
        "changes": {"hire_date": hired},
        "reason_code": "",
    }))
    .unwrap();
    let filed =
        f.hr.correct_employee(
            f.principal.clone(),
            &passkey_service(),
            employee,
            body,
            SECOND,
        )
        .await
        .unwrap();
    assert!(
        filed.pending_request.is_none(),
        "a first value applies at once"
    );
    let due = acquisitions(&f, &pool, employee).await;
    assert_eq!(due.len(), 4, "one per insurer: {due:?}");
    assert!(
        due.iter().all(|line| line.effective_date == hired),
        "{due:?}"
    );
    for step in enrolment_steps(&f, employee).await {
        assert_ne!(step.due_disposition, "UNKNOWN", "{step:?}");
        assert!(step.filing_obligation_id.is_some(), "{step:?}");
    }
}

async fn enrolment_steps(f: &Fixture, employee: Uuid) -> Vec<CaseItem> {
    let steps: Vec<CaseItem> =
        f.hr.employee_lifecycle_cases(f.principal.clone(), employee)
            .await
            .unwrap()
            .into_iter()
            .filter(|case| case.kind == "HIRE")
            .flat_map(|case| case.items)
            .filter(|step| step.filing_kind.as_deref() == Some("ACQUIRE"))
            .collect();
    assert_eq!(steps.len(), 4, "one per insurer: {steps:?}");
    steps
}

async fn unrecorded(f: &Fixture, pool: &PgPool, key: &str) -> (Uuid, Uuid) {
    operate(f, pool).await;
    let mut body = f.body(key, "REGULAR");
    body.hire_date = None;
    let employee = f.create(body).await.unwrap().employee_id();
    let event = sqlx::query_scalar(
        "SELECT id FROM employee_lifecycle_events WHERE employee_id = $1 AND event_type = 'ONBOARD'",
    )
    .bind(employee)
    .fetch_one(pool)
    .await
    .unwrap();
    (employee, event)
}

/// The worker's own request sets a clock whether or not HR has recorded the hire date. An earlier
/// release listed the enrolment without one, so such requests exist.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_requested_enrolment_shows_without_a_hire_date(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let (employee, event) = unrecorded(&f, &pool, "hire-requested").await;
    sqlx::query(
        "INSERT INTO insurance_filing_requests \
         (org_id, employee_id, source_event_id, filing_kind, anchor_on, actor, idempotency_key, request_hash) \
         VALUES ($1, $2, $3, 'ACQUIRE_REQUESTED', $4, $5, 'asked', 'synthetic')",
    )
    .bind(f.principal.org_id.as_uuid())
    .bind(employee)
    .bind(event)
    .bind(today_kst())
    .bind(f.principal.user_id.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let due = acquisitions(&f, &pool, employee).await;
    assert!(due.iter().any(|line| line.insurer == "EI"), "{due:?}");
}

/// A start HR recorded is a day somebody gave, though the hire date field is still empty: that event
/// leaves the pending status.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_recorded_start_is_a_day_to_count_from(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let (employee, event) = unrecorded(&f, &pool, "hire-started").await;
    let mut tx = pool.begin().await.unwrap();
    // The ledger is append-only; the test writes the event as that start would have left it.
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE employee_lifecycle_events SET from_status = 'PRE_HIRE' WHERE id = $1")
        .bind(event)
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(acquisitions(&f, &pool, employee).await.len(), 4);
}
