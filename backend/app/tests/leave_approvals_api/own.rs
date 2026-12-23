// SPDX-License-Identifier: LicenseRef-Proprietary
//! What becomes of a request its approver cannot settle: the applicant takes it back, more days
//! than are left are rejected or returned, and the only approver decides their own on the record.
use crate::{people, step_up::Keys, world::*};
use console_kernel_core::{OrgId, UserId};
use console_platform_auth::{MobilePasskeyStepUpBinding, MobileStepUpActionKind};
use http::StatusCode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

fn withdraw(id: &str) -> String {
    format!(
        "/api/v2/leave/requests/{}/withdraw",
        id.trim_start_matches("leave:")
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_applicant_takes_back_only_their_own_undecided_request(owner: PgPool) {
    let w = world(owner).await;
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    for other in [&w.teammate, &w.lead] {
        let (status, _) = w.call(other, "POST", &withdraw(&id), None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    // Twice changes nothing more.
    for _ in 0..2 {
        let (status, body) = w.call(&w.requester, "POST", &withdraw(&id), None).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    }
    assert_eq!(w.status(&id).await, ("withdrawn".into(), 0));
    assert!(w.pending(&w.lead).await.is_empty());
    let (_, mine) = w.call(&w.requester, "GET", "/api/v2/me/leave", None).await;
    assert!(
        !mine.to_string().contains(id.trim_start_matches("leave:")),
        "{mine}"
    );
    let read = w.open(&w.requester, &id).await;
    assert_eq!(
        (&read["status"]["key"], &read["my_actions"]["kind"]),
        (&json!("CANCELLED"), &json!("none"))
    );

    // The dates are free again, and once decided the request stays.
    let again = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let seen = w.open(&w.lead, &again).await;
    let (status, body) = w.decide(&w.lead, &again, &seen, "APPROVE", "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = w.call(&w.requester, "POST", &withdraw(&again), None).await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, "leave_withdraw_already_decided"),
        "{body}"
    );
    assert_eq!(w.status(&again).await, ("approved".into(), 1));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn more_days_than_are_left_are_rejected_or_returned_and_never_approved(owner: PgPool) {
    let w = world(owner).await;
    for (decision, status) in [("REJECT", "rejected"), ("RETURN", "returned")] {
        let id = w
            .request(&w.requester, "2026-07-06", "2026-07-08", None)
            .await;
        // The leave a person has is not refused.
        let enough = w.open(&w.lead, &id).await;
        assert_eq!(enough["my_actions"]["over_balance"], Value::Null);
        let (answer, body) = w.decide(&w.lead, &id, &enough, decision, "").await;
        assert_eq!(
            (answer, code(&body)),
            (StatusCode::CONFLICT, "approval_decision_unavailable"),
            "{decision}: {body}"
        );

        balance(&w.owner, "Requester", 2).await;
        let short = w.open(&w.lead, &id).await;
        assert_eq!(
            (
                &short["decision_refusal"],
                &short["my_actions"]["over_balance"]
            ),
            (
                &json!("leave_balance_insufficient"),
                &json!({ "charge_units": "3.000000", "remaining_units": "2.000000" })
            )
        );
        let (answer, body) = w.decide(&w.lead, &id, &short, "APPROVE", "").await;
        assert_eq!(
            (answer, code(&body)),
            (StatusCode::CONFLICT, "leave_balance_insufficient")
        );
        let (answer, receipt) = w
            .decide(&w.lead, &id, &short, decision, "Two days are left")
            .await;
        assert_eq!(answer, StatusCode::OK, "{decision}: {receipt}");
        assert_eq!(w.status(&id).await, (status.into(), 0));
        let mine = w.open(&w.requester, &id).await;
        assert_eq!(mine["summary"], "Two days are left");
        balance(&w.owner, "Requester", 15).await;
    }

    // Asking for another time has its own ground, which the balance does not touch.
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-08", None)
        .await;
    balance(&w.owner, "Requester", 2).await;
    set(&w.owner, "UPDATE employees SET employment_status = 'ON_LEAVE' WHERE org_id = $1 AND name <> 'Requester'").await;
    let seen = w.open(&w.lead, &id).await;
    let (answer, body) = w
        .decide(&w.lead, &id, &seen, "TIME_CHANGE", "A later week?")
        .await;
    assert_eq!(answer, StatusCode::OK, "{body}");
}

async fn account(w: &World, name: &str) -> UserId {
    let id: Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE org_id = $1 AND display_name = $2")
            .bind(OrgId::one().as_uuid())
            .bind(name)
            .fetch_one(&w.owner)
            .await
            .unwrap();
    UserId::from_uuid(id)
}

/// The lead's approval of their own request, its passkey bound to the offer in `seen`.
async fn approve_alone(
    w: &World,
    keys: &mut Keys,
    id: &str,
    seen: &Value,
    acknowledged: bool,
) -> (StatusCode, Value) {
    let request = Uuid::parse_str(id.trim_start_matches("leave:")).unwrap();
    let offer = &seen["my_actions"]["sole_holder"];
    let binding = MobilePasskeyStepUpBinding::bound(
        MobileStepUpActionKind::ExceptionDecide,
        request,
        offer["payload_hash"]
            .as_str()
            .unwrap_or(&"0".repeat(64))
            .to_owned(),
    );
    let lead = account(w, "TeamLead").await;
    let proof = keys
        .assert_json(&w.owner, OrgId::one(), lead, binding)
        .await;
    let body = json!({
        "decision": "APPROVE", "seen_fingerprint": seen["fingerprint"],
        "sole_holder_acknowledged": acknowledged, "sole_holder_step_up": proof,
    });
    w.call(
        &w.lead,
        "POST",
        &format!("/api/v1/approvals/{id}/decision"),
        Some(body),
    )
    .await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_only_approver_approves_their_own_leave_on_a_recorded_exception(owner: PgPool) {
    let w = world(owner).await;
    let mut keys = Keys::new();
    set(&w.owner, "INSERT INTO tenant_module_enrollments (org_id, module_key, enabled, change_ref) VALUES ($1, 'integrity', true, 'test')").await;
    let id = w.request(&w.lead, "2026-07-06", "2026-07-07", None).await;
    let seen = w.open(&w.lead, &id).await;
    assert_eq!(
        (
            &seen["decision_refusal"],
            &seen["my_actions"]["kind"],
            &seen["my_actions"]["sole_holder"]["self_receipt"]
        ),
        (&Value::Null, &json!("approve"), &json!(true)),
        "{seen}"
    );

    // Without the acknowledgement or the passkey nothing is written, and never in bulk.
    let (status, body) = approve_alone(&w, &mut keys, &id, &seen, false).await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::UNPROCESSABLE_ENTITY, "acknowledge_sole_holder"),
        "{body}"
    );
    let plain = json!({ "decision": "APPROVE", "seen_fingerprint": seen["fingerprint"], "sole_holder_acknowledged": true });
    let path = format!("/api/v1/approvals/{id}/decision");
    let (status, _) = w.call(&w.lead, "POST", &path, Some(plain)).await;
    assert_eq!(status, StatusCode::PRECONDITION_REQUIRED);
    let bulk = json!({ "items": [{ "id": id, "revision": 1, "decision": "APPROVE" }] });
    let (_, result) = w
        .call(
            &w.lead,
            "POST",
            "/api/v1/approvals/bulk-decision",
            Some(bulk),
        )
        .await;
    assert_ne!(result["results"][0]["document_status"], "APPROVED");
    assert_eq!(w.status(&id).await, ("pending".into(), 0));

    let (status, body) = approve_alone(&w, &mut keys, &id, &seen, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(w.status(&id).await, ("approved".into(), 2));
    // One spent exception, one finding, one notice and one decision, all of this request.
    for (what, sql) in [
        (
            "exception",
            "SELECT count(*) FROM governed_exceptions x JOIN leave_requests r ON r.sole_holder_exception_id = x.id AND r.id = x.subject_id WHERE x.org_id = $1 AND x.rule_code = 'LEAVE_SOLE_HOLDER' AND x.consumed_at IS NOT NULL AND x.review_due_at IS NOT NULL",
        ),
        (
            "finding",
            "SELECT count(*) FROM governance_findings f JOIN leave_requests r ON r.id::text = f.entity_id WHERE f.org_id = $1 AND f.detector_id = 'anomaly.self_approval'",
        ),
        (
            "notice",
            "SELECT count(*) FROM notifications WHERE org_id = $1 AND body = 'leave_request.sole_holder.self_receipt.v1'",
        ),
        (
            "decision",
            "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'leave_request.decide' AND after_snap ? 'sole_holder_exception_id'",
        ),
    ] {
        assert_eq!(one::<i64>(&w.owner, sql).await, 1, "{what}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn another_approver_ends_the_offer_and_reviews_what_was_approved_alone(owner: PgPool) {
    let w = world(owner).await;
    let mut keys = Keys::new();
    let first = w.request(&w.lead, "2026-07-06", "2026-07-06", None).await;
    let next = w.request(&w.lead, "2026-07-08", "2026-07-08", None).await;
    let seen = w.open(&w.lead, &first).await;
    let (status, body) = approve_alone(&w, &mut keys, &first, &seen, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let offered = w.open(&w.lead, &next).await;

    // An approver whose account is not linked cannot decide yet: they are asked to link it.
    let (second_id, second) = w.unlinked_approver("second", &Scope::Tenant).await;
    let asked = w.open(&w.lead, &next).await;
    assert_eq!(
        asked["my_actions"],
        json!({ "kind": "none", "link_requests": [{ "id": second_id, "name": "second" }] })
    );
    people::bind_user_to_distinct_person(&w.owner, second_id).await;

    let (status, body) = approve_alone(&w, &mut keys, &next, &offered, true).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(w.status(&next).await.0, "pending");
    assert_eq!(
        w.open(&w.lead, &next).await["decision_refusal"],
        "leave_decide_requester_forbidden"
    );

    // The one who approved alone is not asked to review it; the other approver is, once.
    let reviews = async |token: &str| {
        let (status, home) = w.call(token, "GET", "/api/v1/me/action-inbox", None).await;
        assert_eq!(status, StatusCode::OK, "{home}");
        home["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["kind"] == "leave_sole_holder_review")
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(reviews(&w.lead).await.is_empty());
    let waiting = reviews(&second).await;
    assert_eq!(waiting.len(), 1);
    assert_eq!(
        waiting[0]["links"][0],
        json!({ "kind": "approval_run", "id": first })
    );
    let exception = Uuid::parse_str(waiting[0]["links"][1]["id"].as_str().unwrap()).unwrap();
    let path = format!("/api/v1/approvals/leave_sole_holder:{exception}/sole-holder-review");
    let lead = account(&w, "TeamLead").await;
    for (token, user, expected) in [
        (&w.lead, lead, StatusCode::FORBIDDEN),
        (&second, second_id, StatusCode::OK),
    ] {
        let hash = hex::encode(Sha256::digest(br#"{"acknowledged":true}"#));
        let binding = MobilePasskeyStepUpBinding::bound(
            MobileStepUpActionKind::ExceptionDecide,
            exception,
            hash,
        );
        let proof = keys
            .assert_json(&w.owner, OrgId::one(), user, binding)
            .await;
        let (status, body) = w
            .call(token, "POST", &path, Some(json!({ "step_up": proof })))
            .await;
        assert_eq!(status, expected, "{body}");
    }
    assert!(reviews(&second).await.is_empty());
}
