// SPDX-License-Identifier: LicenseRef-Proprietary
//! What nobody can approve as it stands goes back to whoever filed it.
use crate::{support::call_json, world::*};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// Reports and confirms that the requester's last day of work is `last_day`.
async fn exit(w: &World, last_day: &str) {
    let employee: Uuid = one(
        &w.owner,
        "SELECT id FROM employees WHERE org_id = $1 AND name = 'Requester'",
    )
    .await;
    let path = "/api/v1/hr/exit-cases";
    let case = json!({ "employee_id": employee, "effective_exit_date": last_day, "site_manager_note": "Note", "exit_reason_code": "PERSONAL" });
    let key = Uuid::new_v4().to_string();
    let headers = [("idempotency-key", key.as_str())];
    let report = call_json(
        w.app.clone(),
        "POST",
        path,
        Some(&w.lead),
        Some(case),
        &headers,
    );
    let (status, _, case) = report.await;
    assert_eq!(status, StatusCode::CREATED, "{case}");
    let signoffs = json!({ "signoffs": { "privacy_notice_ack": true, "korean_labor_law_ack": true, "payroll_cutoff_ack": true, "retirement_settlement_ack": true } });
    let confirm = format!("{path}/{}/confirm", case["id"].as_str().unwrap());
    let (status, body) = w.call(&w.lead, "POST", &confirm, Some(signoffs)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// Nobody approves or rejects `id`, for `refusal`; the applicant gets it back.
async fn only_returned(w: &World, id: &str, refusal: &str) {
    let seen = w.open(&w.lead, id).await;
    assert_eq!(
        (&seen["decision_refusal"], &seen["my_actions"]["send_back"]),
        (&json!(refusal), &json!({ "reject": false })),
        "{seen}"
    );
    for decision in ["APPROVE", "REJECT"] {
        let (status, body) = w.decide(&w.lead, id, &seen, decision, "").await;
        assert_eq!(
            (status, code(&body)),
            (StatusCode::CONFLICT, refusal),
            "{decision}"
        );
    }
    let (status, receipt) = w
        .decide(&w.lead, id, &seen, "RETURN", "File it again")
        .await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(w.status(id).await.0, "returned");
}

/// The last day of work is still ahead, so the person is at work today and placed until that day.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn leave_past_a_confirmed_last_day_ahead_is_decided_for_the_days_before_it(owner: PgPool) {
    let w = world(owner).await;
    sqlx::query("INSERT INTO attendance_public_holidays (holiday_date, name, kind, substitute_for, basis, edition) VALUES ('2099-01-01', 'New Year', 'NATIONAL', NULL, 'LAW', '2099')")
        .execute(&w.owner).await.unwrap();
    let across = w
        .request(&w.requester, "2099-07-08", "2099-07-13", None)
        .await;
    let after = w
        .request(&w.requester, "2099-07-14", "2099-07-14", None)
        .await;
    assert_eq!(
        w.open(&w.lead, &across).await["leave"]["charge_units"],
        "4.000000"
    );
    exit(&w, "2099-07-10").await;

    let seen = w.open(&w.lead, &across).await;
    assert_eq!(
        (&seen["decision_refusal"], &seen["leave"]["charge_units"]),
        (&Value::Null, &json!("3.000000")),
        "{seen}"
    );
    let (status, receipt) = w.decide(&w.lead, &across, &seen, "APPROVE", "").await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(w.status(&across).await, ("approved".into(), 3));

    let seen = w.open(&w.lead, &after).await;
    assert_eq!(
        (&seen["decision_refusal"], &seen["my_actions"]["send_back"]),
        (
            &json!("leave_no_scheduled_workdays"),
            &json!({ "reject": true })
        ),
        "{seen}"
    );
    let (status, receipt) = w
        .decide(&w.lead, &after, &seen, "RETURN", "After the last day")
        .await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn leave_on_days_without_a_schedule_is_returned(owner: PgPool) {
    let w = world(owner).await;
    // The seeded schedule starts in 2026.
    let id = w
        .request(&w.requester, "2025-12-15", "2025-12-16", None)
        .await;
    only_returned(&w, &id, "leave_calendar_review_required").await;
    let recorded: Option<Value> = one(
        &w.owner,
        "SELECT NULLIF(before_snap->'ledger'->'charge_units', 'null') FROM audit_events WHERE org_id = $1 AND action = 'leave_request.decide'",
    )
    .await;
    assert_eq!(recorded, None, "nobody knew what the days cost");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_balance_nobody_entered_is_not_none_left(owner: PgPool) {
    let w = world(owner).await;
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    balance(&w.owner, "Requester", None).await;
    let row = w.listed(&w.lead).await;
    assert_eq!(
        (&row["decision_refusal"], &row["leave"]["remaining_units"]),
        (&json!("leave_balance_unknown"), &Value::Null)
    );
    assert_eq!(
        w.bulk(&w.lead, &[(&id, 1, "1.000000")]).await,
        ["leave_balance_unknown"]
    );
    // The older decision route reads no balance, so the database says it.
    let older = format!(
        "/api/v2/leave/requests/{}/decide",
        id.trim_start_matches("leave:")
    );
    let approve = json!({ "decision": "approve", "expected_version": 1 });
    let (_, body) = w.call(&w.lead, "POST", &older, Some(approve)).await;
    assert_eq!(code(&body), "leave_balance_unknown", "{body}");
    only_returned(&w, &id, "leave_balance_unknown").await;
    let left: Option<i32> = one(
        &w.owner,
        "SELECT leave_remaining::int FROM employees WHERE org_id = $1 AND name = 'Requester'",
    )
    .await;
    assert_eq!(left, None, "a returned request enters no balance either");
}
