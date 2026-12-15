// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Owner rule: during SETUP a lifecycle event is rescinded or corrected with no reason asked;
//! a rescission records SETUP_ENTRY. After go-live the same request without a reason is refused.

#[allow(dead_code)]
#[path = "emp_create/fixture.rs"]
mod fixture;
#[path = "support/go_live.rs"]
mod go_live;
#[path = "support/lifecycle_grant.rs"]
mod lifecycle_grant;

use console_hr_adapter_postgres::clock::today_kst;
use serde_json::json;
use sqlx::PgPool;
use time::Duration;
use uuid::Uuid;

async fn appointed(pool: &PgPool) -> (fixture::Fixture, Uuid, Uuid) {
    let f = fixture::fixture(pool.clone()).await;
    let mut body = f.body("lifecycle-setup-reason", "REGULAR");
    body.hire_date = Some((today_kst() - Duration::days(1)).to_string());
    let employee = f.create(body).await.unwrap().employee_id();
    let org = *f.principal.org_id.as_uuid();
    lifecycle_grant::grant(pool, org, *f.principal.user_id.as_uuid()).await;
    let event = serde_json::from_value(json!({
        "event_type": "APPOINT", "effective_date": today_kst().to_string(),
        "comment": "setup reason check", "to_job": "Synthetic duties"
    }))
    .unwrap();
    let recorded =
        f.hr.record_lifecycle_event(
            f.principal.clone(),
            employee,
            Uuid::new_v4().to_string(),
            event,
        )
        .await
        .unwrap();
    let id = Uuid::parse_str(recorded["id"].as_str().unwrap()).unwrap();
    (f, employee, id)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_rescission_without_a_reason_records_the_setup_reason(pool: PgPool) {
    let (f, employee, id) = appointed(&pool).await;
    let body = serde_json::from_value(json!({ "confirm_cascades": true })).unwrap();
    f.hr.rescind_lifecycle_event(f.principal.clone(), employee, id, body)
        .await
        .unwrap();
    let reason: String = sqlx::query_scalar(
        "SELECT reason_code FROM employee_lifecycle_events WHERE voids_event_id = $1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(reason, "SETUP_ENTRY");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_rescission_without_a_reason_is_refused(pool: PgPool) {
    let (f, employee, id) = appointed(&pool).await;
    go_live::go_live(&pool, *f.principal.org_id.as_uuid()).await;
    let body = serde_json::from_value(json!({ "confirm_cascades": true })).unwrap();
    let refused =
        f.hr.rescind_lifecycle_event(f.principal.clone(), employee, id, body)
            .await
            .unwrap_err();
    assert_eq!(refused.status, http::StatusCode::UNPROCESSABLE_ENTITY);
}

fn correction() -> console_hr_adapter_postgres::lifecycle::correct::CorrectLifecycleEventRequest {
    serde_json::from_value(json!({"replacement": {
        "event_type": "APPOINT", "effective_date": today_kst().to_string(),
        "comment": "setup reason check, corrected", "to_job": "Synthetic duties"
    }}))
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_correction_without_a_reason_is_accepted(pool: PgPool) {
    let (f, employee, id) = appointed(&pool).await;
    f.hr.correct_lifecycle_event(f.principal.clone(), employee, id, correction(), None)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_correction_without_a_reason_is_refused(pool: PgPool) {
    let (f, employee, id) = appointed(&pool).await;
    go_live::go_live(&pool, *f.principal.org_id.as_uuid()).await;
    let refused =
        f.hr.correct_lifecycle_event(f.principal.clone(), employee, id, correction(), None)
            .await
            .unwrap_err();
    assert_eq!(refused.status, http::StatusCode::UNPROCESSABLE_ENTITY);
}
