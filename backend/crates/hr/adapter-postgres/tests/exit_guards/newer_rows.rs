// SPDX-License-Identifier: LicenseRef-Proprietary
//! During an update two releases share one database, and after a rollback this one is alone with what
//! the newer one wrote. It has to read an exit without a text, with a way of delivery it cannot record
//! itself, or without a reason, and to let it take effect on its date.
use super::*;

/// What the next release widens; nothing in this one writes such a row.
async fn widen(pool: &PgPool) {
    for constraint in [
        "employee_exit_cases_site_manager_note_check",
        "employee_exit_cases_notice_method",
        "employee_exit_cases_notice_complete",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "ALTER TABLE employee_exit_cases DROP CONSTRAINT {constraint}"
        )))
        .execute(pool)
        .await
        .unwrap();
    }
}

/// A confirmed dismissal of `employee`, `days` from today.
async fn dismissal(w: &World, employee: Uuid, days: i64) -> (Uuid, Uuid) {
    let today = (time::OffsetDateTime::now_utc() + Duration::hours(9)).date();
    let on = (today + Duration::days(days)).to_string();
    let c = report(w, employee, Some("DISCIPLINARY_DISMISSAL"), &on)
        .await
        .unwrap();
    let c = confirm(
        w,
        &c,
        json!({"notice_disposition":{"kind":"PAY_IN_LIEU"},"dismissal_notice":notice(&today.to_string())}),
    )
    .await
    .unwrap();
    assert_eq!(c["exit_event_state"], "SCHEDULED");
    let id = |key: &str| c[key].as_str().unwrap().parse().unwrap();
    (id("id"), id("exit_lifecycle_event_id"))
}

async fn outcome(pool: &PgPool, event: Uuid) -> (String, Option<String>) {
    sqlx::query_as("SELECT state,failure_code FROM employee_lifecycle_events WHERE id=$1")
        .bind(event)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_exit_the_next_release_wrote_is_read_and_takes_effect(pool: PgPool) {
    let w = live(&pool).await;
    let (delivered, delivered_event) = dismissal(&w, w.in_a, 20).await;
    let (open, open_event) = dismissal(&w, w.in_b, 20).await;
    widen(&pool).await;
    sqlx::query("UPDATE employee_exit_cases SET site_manager_note='',dismissal_notice_method='IN_PERSON',dismissal_notice_evidence_ref=NULL WHERE id=$1")
        .bind(delivered)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE employee_exit_cases SET site_manager_note='',exit_reason_code=NULL,notice_disposition=NULL,dismissal_notice_reason=NULL,dismissal_notice_served_on=NULL,dismissal_notice_method=NULL,dismissal_notice_evidence_ref=NULL WHERE id=$1")
        .bind(open)
        .execute(&pool)
        .await
        .unwrap();

    let register = console_compliance_adapter_postgres::statutory::load_statutory_register(
        &mut pool.acquire().await.unwrap(),
    )
    .await
    .unwrap();
    let read = async |id: Uuid| {
        let case = w.hr.exit_case(w.hr(w.hr_one), id, &register).await;
        serde_json::to_value(case.unwrap()).unwrap()
    };
    let query = serde_json::from_value(json!({})).unwrap();
    let page = w.hr.list_exit_cases(w.hr(w.hr_one), query).await.unwrap();
    assert_eq!(page.total, 2);
    let case = read(delivered).await;
    assert_eq!(case["site_manager_note"], "");
    assert_eq!(case["dismissal_notice"]["method"], "IN_PERSON");
    assert_eq!(case["dismissal_notice"]["evidence_ref"], "");
    let case = read(open).await;
    assert!(case.get("exit_reason_code").is_none_or(Value::is_null));
    assert!(case.get("dismissal_notice").is_none_or(Value::is_null));

    let today = (time::OffsetDateTime::now_utc() + Duration::hours(9)).date();
    w.hr.apply_due(today + Duration::days(21)).await.unwrap();
    for event in [delivered_event, open_event] {
        assert_eq!(outcome(&pool, event).await, ("APPLIED".to_owned(), None));
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_open_reason_is_asked_where_a_protected_period_covers_the_exit(pool: PgPool) {
    let w = live(&pool).await;
    let (open, event) = dismissal(&w, w.in_a, 20).await;
    widen(&pool).await;
    sqlx::query("UPDATE employee_exit_cases SET exit_reason_code=NULL WHERE id=$1")
        .bind(open)
        .execute(&pool)
        .await
        .unwrap();
    let today = (time::OffsetDateTime::now_utc() + Duration::hours(9)).date();
    leave(&w, w.in_a, "WORK_INJURY", &today.to_string(), None).await;
    w.hr.apply_due(today + Duration::days(21)).await.unwrap();
    assert_eq!(
        outcome(&pool, event).await,
        (
            "APPLY_FAILED".to_owned(),
            Some("exit_reason_required".to_owned())
        )
    );
}
