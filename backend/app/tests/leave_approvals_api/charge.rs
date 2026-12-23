// SPDX-License-Identifier: LicenseRef-Proprietary
//! Approving a charge nobody has set by hand, and approving many at once.
use crate::world::*;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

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

    set(&w.owner, "INSERT INTO attendance_schedule_layers (id, org_id, scope_kind, legal_entity_id, pattern_id, effective_from, version, created_by, idempotency_key, request_fingerprint) \
        SELECT gen_random_uuid(), org_id, scope_kind, legal_entity_id, pattern_id, '2025-01-01', 1, created_by, gen_random_uuid()::text, repeat('c', 64) FROM attendance_schedule_layers WHERE org_id = $1").await;
    sqlx::query("INSERT INTO attendance_public_holidays (holiday_date, name, kind, substitute_for, basis, edition) VALUES ('2025-12-25', 'Christmas', 'NATIONAL', NULL, 'LAW', '2025') ON CONFLICT DO NOTHING")
        .execute(&w.owner).await.unwrap();
    let known = w.open(&w.lead, &id).await;
    assert_eq!(
        (&known["decision_refusal"], &known["leave"]["charge_units"]),
        (&Value::Null, &json!("2.000000")),
        "{known}"
    );
    // In bulk nobody has seen that charge, so it is approved on the document only.
    let bulk = json!({ "items": [{ "id": id, "revision": 1, "decision": "APPROVE" }] });
    let (_, result) = w
        .call(
            &w.lead,
            "POST",
            "/api/v1/approvals/bulk-decision",
            Some(bulk),
        )
        .await;
    assert_eq!(
        result["results"][0]["error_code"], "leave_calendar_review_required",
        "{result}"
    );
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
    let item = |id: &str, revision: i64, decision: &str| json!({ "id": id, "revision": revision, "decision": decision });
    let body = json!({ "items": [item(&fine, 1, "APPROVE"), item(&short, 1, "APPROVE"), item(&stale, 9, "APPROVE"), item(&stale, 1, "RETURN"), item(&Uuid::new_v4().to_string(), 1, "APPROVE")] });
    let (status, result) = w
        .call(
            &w.lead,
            "POST",
            "/api/v1/approvals/bulk-decision",
            Some(body),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    let outcomes: Vec<_> = result["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            r["error_code"]
                .as_str()
                .or(r["document_status"].as_str())
                .unwrap()
        })
        .collect();
    assert_eq!(
        outcomes,
        [
            "APPROVED",
            "leave_balance_insufficient",
            "approval_document_changed",
            "approval_decision_unavailable",
            "bulk_decision_disabled"
        ]
    );
    assert_eq!(w.status(&fine).await, ("approved".into(), 1));
    assert_eq!(w.status(&short).await, ("pending".into(), 0));
    assert_eq!(w.status(&stale).await.0, "pending");
}
