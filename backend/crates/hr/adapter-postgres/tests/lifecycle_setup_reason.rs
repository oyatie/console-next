// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Owner rule: during SETUP a lifecycle event is rescinded, corrected or replaced with no reason
//! asked; a rescission or replacement records SETUP_ENTRY. After go-live the same request without
//! a reason is refused.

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

/// An appointment with no comment, as the record's job-title change sends it.
async fn appoint_unexplained(
    f: &fixture::Fixture,
    employee: Uuid,
) -> Result<serde_json::Value, console_hr_adapter_postgres::HrError> {
    let event = serde_json::from_value(json!({
        "event_type": "APPOINT", "effective_date": today_kst().to_string(),
        "comment": "", "to_job": "Synthetic other duties"
    }))
    .unwrap();
    f.hr.record_lifecycle_event(
        f.principal.clone(),
        employee,
        Uuid::new_v4().to_string(),
        event,
    )
    .await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_event_without_a_comment_records_the_setup_reason(pool: PgPool) {
    let (f, employee, _) = appointed(&pool).await;
    let recorded = appoint_unexplained(&f, employee).await.unwrap();
    let id = Uuid::parse_str(recorded["id"].as_str().unwrap()).unwrap();
    let (reason, comment): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT reason_code, comment FROM employee_lifecycle_events WHERE id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(reason.as_deref(), Some("SETUP_ENTRY"));
    assert_eq!(comment, None);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_an_event_without_a_comment_is_refused(pool: PgPool) {
    let (f, employee, _) = appointed(&pool).await;
    go_live::go_live(&pool, *f.principal.org_id.as_uuid()).await;
    let refused = appoint_unexplained(&f, employee).await.unwrap_err();
    assert_eq!(refused.status, http::StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.message, "comment is required");
}

/// A department fixed during setup: a transfer sent with neither a reason code nor a comment.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_transfer_without_a_reason_records_the_setup_reason(pool: PgPool) {
    let (f, employee, _) = appointed(&pool).await;
    let event = serde_json::from_value(json!({
        "event_type": "TRANSFER", "effective_date": today_kst().to_string(),
        "comment": "", "to_org_unit": "Synthetic other team"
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
    let reason: Option<String> =
        sqlx::query_scalar("SELECT reason_code FROM employee_lifecycle_events WHERE id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(reason.as_deref(), Some("SETUP_ENTRY"));
}

fn uncommented(
    reason_code: Option<&str>,
) -> console_hr_adapter_postgres::lifecycle::correct::CorrectLifecycleEventRequest {
    serde_json::from_value(json!({"reason_code": reason_code, "replacement": {
        "event_type": "APPOINT", "effective_date": today_kst().to_string(),
        "comment": "", "to_job": "Synthetic duties"
    }}))
    .unwrap()
}

/// A setup event recorded with no comment is corrected the same way: nothing asked, the setup reason kept.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_correction_without_a_comment_records_the_setup_reason(pool: PgPool) {
    let (f, employee, id) = appointed(&pool).await;
    let corrected =
        f.hr.correct_lifecycle_event(f.principal.clone(), employee, id, uncommented(None), None)
            .await
            .unwrap();
    let (reason, comment): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT reason_code, comment FROM employee_lifecycle_events WHERE id = $1")
            .bind(corrected.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(reason.as_deref(), Some("SETUP_ENTRY"));
    assert_eq!(comment, None);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_correction_without_a_comment_is_refused(pool: PgPool) {
    let (f, employee, id) = appointed(&pool).await;
    go_live::go_live(&pool, *f.principal.org_id.as_uuid()).await;
    let refused =
        f.hr.correct_lifecycle_event(
            f.principal.clone(),
            employee,
            id,
            uncommented(Some("INPUT_ERROR")),
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(refused.status, http::StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.message, "comment is required");
}

/// A null reason and a missing one read alike, blank, so setup records its own reason.
#[test]
fn a_null_or_missing_reason_reads_blank() {
    use console_hr_adapter_postgres::lifecycle::correct::CorrectLifecycleEventRequest;
    use console_hr_adapter_postgres::lifecycle::void::RescindLifecycleEventRequest;
    let missing: CorrectLifecycleEventRequest =
        serde_json::from_value(json!({"replacement": {}})).unwrap();
    assert_eq!(missing.reason_code, "");
    assert_eq!(uncommented(None).reason_code, "");
    for body in [json!({}), json!({"reason_code": null})] {
        let rescind: RescindLifecycleEventRequest = serde_json::from_value(body).unwrap();
        assert_eq!(rescind.reason_code, "");
    }
}

/// A promotion scheduled ahead, then one of the same day that names it as the one it replaces,
/// with no reason for the replacement.
async fn reschedule(
    pool: &PgPool,
    live: bool,
) -> (
    Result<serde_json::Value, console_hr_adapter_postgres::HrError>,
    Uuid,
) {
    let (f, employee, _) = appointed(pool).await;
    if live {
        go_live::go_live(pool, *f.principal.org_id.as_uuid()).await;
    }
    let on = (today_kst() + Duration::days(30)).to_string();
    let promote = |extra: serde_json::Value| {
        let mut body = json!({
            "event_type": "PROMOTE", "effective_date": on, "comment": "scheduled ahead",
            "reason_code": "REGULAR_PROMOTION", "to_position": "Synthetic grade",
            "signoffs": {"privacy_notice_ack": true, "korean_labor_law_ack": true}
        });
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value(body).unwrap()
    };
    let first =
        f.hr.record_lifecycle_event(
            f.principal.clone(),
            employee,
            Uuid::new_v4().to_string(),
            promote(json!({})),
        )
        .await
        .unwrap();
    let first = Uuid::parse_str(first["id"].as_str().unwrap()).unwrap();
    let again =
        f.hr.record_lifecycle_event(
            f.principal.clone(),
            employee,
            Uuid::new_v4().to_string(),
            promote(json!({ "replaces_event_id": first })),
        )
        .await;
    (again, first)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_replacement_of_a_scheduled_event_without_a_reason_records_the_setup_reason(
    pool: PgPool,
) {
    let (again, first) = reschedule(&pool, false).await;
    again.unwrap();
    let (state, code): (String, Option<String>) = sqlx::query_as(
        "SELECT state, cancel_reason_code FROM employee_lifecycle_events WHERE id = $1",
    )
    .bind(first)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (state.as_str(), code.as_deref()),
        ("CANCELLED", Some("SETUP_ENTRY"))
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_replacement_without_a_reason_is_refused(pool: PgPool) {
    let (again, first) = reschedule(&pool, true).await;
    let refused = again.unwrap_err();
    assert_eq!(
        (refused.status, refused.code),
        (
            http::StatusCode::UNPROCESSABLE_ENTITY,
            "reason_code_required"
        )
    );
    let state: String =
        sqlx::query_scalar("SELECT state FROM employee_lifecycle_events WHERE id = $1")
            .bind(first)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(state, "SCHEDULED", "nothing was replaced");
}
