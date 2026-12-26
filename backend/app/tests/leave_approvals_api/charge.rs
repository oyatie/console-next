// SPDX-License-Identifier: LicenseRef-Proprietary
//! Approving a charge nobody has set by hand, and approving many at once.
use crate::world::*;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// The seeded schedule from 2025 on, with that year's holidays: until then the server cannot say
/// what a day of 2025 costs.
async fn schedule_2025(w: &World) {
    set(&w.owner, "INSERT INTO attendance_schedule_layers (id, org_id, scope_kind, legal_entity_id, pattern_id, effective_from, version, created_by, idempotency_key, request_fingerprint) \
        SELECT gen_random_uuid(), org_id, scope_kind, legal_entity_id, pattern_id, '2025-01-01', 1, created_by, gen_random_uuid()::text, repeat('c', 64) FROM attendance_schedule_layers WHERE org_id = $1").await;
    sqlx::query("INSERT INTO attendance_public_holidays (holiday_date, name, kind, substitute_for, basis, edition) VALUES ('2025-12-25', 'Christmas', 'NATIONAL', NULL, 'LAW', '2025') ON CONFLICT DO NOTHING")
        .execute(&w.owner).await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_request_filed_before_its_schedule_is_charged_when_it_is_approved(owner: PgPool) {
    let w = world(owner).await;
    // The seeded schedule starts in 2026, so this request carries no charge yet.
    let id = w
        .request(&w.requester, "2025-12-15", "2025-12-16", None)
        .await;
    let unknown = w.open(&w.lead, &id).await;
    assert_eq!(
        (
            &unknown["decision_refusal"],
            &unknown["leave"]["charge_units"]
        ),
        (&json!("leave_calendar_review_required"), &Value::Null)
    );

    let row = w.listed(&w.lead).await;
    assert_eq!(
        (&row["decision_refusal"], &row["leave"]["charge_units"]),
        (&json!("leave_calendar_review_required"), &Value::Null)
    );

    schedule_2025(&w).await;
    let known = w.open(&w.lead, &id).await;
    let row = w.listed(&w.lead).await;
    for shown in [&known, &row] {
        assert_eq!(
            (&shown["decision_refusal"], &shown["leave"]["charge_units"]),
            (&Value::Null, &json!("2.000000")),
            "{shown}"
        );
    }
    // Whoever saw no charge, or another one, approves nothing.
    for charge in ["", "1.000000"] {
        assert_eq!(
            w.bulk(&w.lead, &[(&id, 1, charge)]).await,
            ["approval_document_changed"]
        );
    }
    let (status, receipt) = w.decide(&w.lead, &id, &known, "APPROVE", "").await;
    assert_eq!(status, StatusCode::OK, "one administrator alone: {receipt}");
    let origin: String = one(
        &w.owner,
        "SELECT resolution_origin FROM leave_charge_resolutions WHERE org_id = $1",
    )
    .await;
    assert_eq!(origin, "automated");
    assert_eq!(w.status(&id).await, ("approved".into(), 2));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bulk_approval_names_each_one_it_leaves(owner: PgPool) {
    let w = world(owner).await;
    let fine = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let short = w
        .request(&w.teammate, "2026-07-06", "2026-07-08", None)
        .await;
    let stale = w
        .request(&w.requester, "2026-07-08", "2026-07-08", None)
        .await;
    balance(&w.owner, "Teammate", 1).await;
    let unknown = Uuid::new_v4().to_string();
    assert_eq!(
        w.bulk(
            &w.lead,
            &[
                (&fine, 1, "1.000000"),
                (&short, 1, "3.000000"),
                (&stale, 9, "1.000000"),
                (&unknown, 1, "")
            ]
        )
        .await,
        [
            "APPROVED",
            "leave_balance_insufficient",
            "approval_document_changed",
            "bulk_decision_disabled"
        ]
    );
    let returned = json!({ "items": [{ "id": stale, "revision": 1, "decision": "RETURN" }] });
    let path = "/api/v1/approvals/bulk-decision";
    let (_, result) = w.call(&w.lead, "POST", path, Some(returned)).await;
    assert_eq!(
        result["results"][0]["error_code"],
        "approval_decision_unavailable"
    );
    assert_eq!(w.status(&fine).await, ("approved".into(), 1));
    assert_eq!(w.status(&short).await, ("pending".into(), 0));
    assert_eq!(w.status(&stale).await.0, "pending");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_january_request_is_charged_when_it_is_approved(owner: PgPool) {
    let w = world(owner).await;
    let id = w
        .request(&w.requester, "2025-01-06", "2025-01-07", None)
        .await;
    schedule_2025(&w).await;
    let seen = w.open(&w.lead, &id).await;
    assert_eq!(seen["leave"]["charge_units"], "2.000000");
    // At once too: the list shows the charge it approves.
    assert_eq!(w.bulk(&w.lead, &[(&id, 1, "2.000000")]).await, ["APPROVED"]);
    assert_eq!(w.status(&id).await, ("approved".into(), 2));
}

/// A holiday the company added after leave was requested for that day.
async fn added_holiday(w: &World, day: &'static str) {
    sqlx::query("INSERT INTO attendance_public_holidays (holiday_date, name, kind, substitute_for, basis, edition) VALUES ($1::text::date, 'Added', 'NATIONAL', NULL, 'LAW', '2026')")
        .bind(day).execute(&w.owner).await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approval_deducts_the_days_as_they_cost_now(owner: PgPool) {
    let w = world(owner).await;
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-07", None)
        .await;
    let filed = w.open(&w.lead, &id).await;
    assert_eq!(filed["leave"]["charge_units"], "2.000000");
    added_holiday(&w, "2026-07-07").await;

    // What was shown is no longer what the days cost: nothing is approved, here or in bulk.
    let (status, body) = w.decide(&w.lead, &id, &filed, "APPROVE", "").await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, "approval_document_changed"),
        "{body}"
    );
    assert_eq!(
        w.bulk(&w.lead, &[(&id, 1, "2.000000")]).await,
        ["approval_document_changed"]
    );
    let row = w.listed(&w.lead).await;
    assert_eq!(
        (
            &row["leave"]["charge_units"],
            &row["leave"]["remaining_after_units"]
        ),
        (&json!("1.000000"), &json!("14.000000")),
        "the list shows what the document does"
    );
    // The older decision route shows no charge, so it deducts none that is out of date.
    let older = format!(
        "/api/v2/leave/requests/{}/decide",
        id.trim_start_matches("leave:")
    );
    let decision = json!({ "decision": "approve", "expected_version": 1 });
    let (status, body) = w.call(&w.lead, "POST", &older, Some(decision)).await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, "leave_calendar_review_required"),
        "{body}"
    );
    assert_eq!(w.status(&id).await, ("pending".into(), 0));

    let now = w.open(&w.lead, &id).await;
    assert_eq!(
        (
            &now["leave"]["charge_units"],
            &now["leave"]["remaining_after_units"],
            &now["leave"]["days"][1]["day_off"]
        ),
        (
            &json!("1.000000"),
            &json!("14.000000"),
            &json!("public_holiday")
        )
    );
    let (status, receipt) = w.decide(&w.lead, &id, &now, "APPROVE", "").await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(w.status(&id).await, ("approved".into(), 1));
    let recorded: String = one(
        &w.owner,
        "SELECT charge_units::text FROM leave_requests WHERE org_id = $1",
    )
    .await;
    assert_eq!(recorded, "1.000000", "the recorded charge is the shown one");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn days_that_cost_nothing_any_more_are_sent_back_and_never_approved(owner: PgPool) {
    let w = world(owner).await;
    let ids = [
        w.request(&w.requester, "2026-07-07", "2026-07-07", None)
            .await,
        w.request(&w.teammate, "2026-07-07", "2026-07-07", None)
            .await,
    ];
    added_holiday(&w, "2026-07-07").await;
    for (id, (decision, status)) in ids
        .iter()
        .zip([("RETURN", "returned"), ("REJECT", "rejected")])
    {
        let seen = w.open(&w.lead, id).await;
        let (_, page) = w.call(&w.lead, "GET", PENDING, None).await;
        for shown in [&seen, &page["items"][0]] {
            assert_eq!(
                (&shown["decision_refusal"], &shown["leave"]["charge_units"]),
                (&json!("leave_no_scheduled_workdays"), &json!("0.000000"))
            );
        }
        assert_eq!(seen["my_actions"]["send_back"], json!({ "reject": true }));
        let (answer, body) = w.decide(&w.lead, id, &seen, "APPROVE", "").await;
        assert_eq!(
            (answer, code(&body)),
            (StatusCode::CONFLICT, "leave_no_scheduled_workdays")
        );
        assert_eq!(w.status(id).await, ("pending".into(), 0));
        let (answer, receipt) = w.decide(&w.lead, id, &seen, decision, "A holiday").await;
        assert_eq!(answer, StatusCode::OK, "{decision}: {receipt}");
        assert_eq!(w.status(id).await, (status.into(), 0));
    }
    // What was decided on is on record: the days cost nothing.
    let recorded: i64 = one(
        &w.owner,
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'leave_request.decide' AND before_snap->'ledger'->'charge_units' = '0'",
    )
    .await;
    assert_eq!(recorded, 2);
}
