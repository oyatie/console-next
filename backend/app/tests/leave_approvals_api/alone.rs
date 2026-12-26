// SPDX-License-Identifier: LicenseRef-Proprietary
//! The only person who can decide leave decides their own on the record, and nobody else does.
use crate::support::{call_json, role_pool};
use crate::{people, step_up::Keys, world::*};
use console_kernel_core::{OrgId, UserId};
use console_platform_auth::{MobilePasskeyStepUpBinding, MobileStepUpActionKind};
use http::StatusCode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) async fn account(w: &World, name: &str) -> UserId {
    let id: Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE org_id = $1 AND display_name = $2")
            .bind(OrgId::one().as_uuid())
            .bind(name)
            .fetch_one(&w.owner)
            .await
            .unwrap();
    UserId::from_uuid(id)
}

/// The approval of the approver's own request on `token`, `user`'s, its passkey bound to the offer in
/// `seen`.
pub(crate) async fn approve_alone(
    w: &World,
    (token, user): (&str, UserId),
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
    let proof = keys
        .assert_json(&w.owner, OrgId::one(), user, binding)
        .await;
    let body = json!({
        "decision": "APPROVE", "seen_fingerprint": seen["fingerprint"],
        "sole_holder_acknowledged": acknowledged, "sole_holder_step_up": proof,
    });
    let path = format!("/api/v1/approvals/{id}/decision");
    w.call(token, "POST", &path, Some(body)).await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_only_approver_approves_their_own_leave_on_a_recorded_exception(owner: PgPool) {
    let w = world(owner).await;
    let mut keys = Keys::new();
    let lead = (w.lead.as_str(), account(&w, "TeamLead").await);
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
    let (status, body) = approve_alone(&w, lead, &mut keys, &id, &seen, false).await;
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

    let (status, body) = approve_alone(&w, lead, &mut keys, &id, &seen, true).await;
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
    let lead = (w.lead.as_str(), account(&w, "TeamLead").await);
    let first = w.request(&w.lead, "2026-07-06", "2026-07-06", None).await;
    let next = w.request(&w.lead, "2026-07-08", "2026-07-08", None).await;
    let seen = w.open(&w.lead, &first).await;
    let (status, body) = approve_alone(&w, lead, &mut keys, &first, &seen, true).await;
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

    let (status, body) = approve_alone(&w, lead, &mut keys, &next, &offered, true).await;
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
    // While leave approval is not released its document does not open, so the review waits with it.
    let held = router(
        role_pool(&w.owner, "console_rt").await,
        role_pool(&w.owner, "console_leave_cmd").await,
        &w.keys,
        "approvals",
    );
    let path = "/api/v1/me/action-inbox";
    let (status, _, home) = call_json(held, "GET", path, Some(&second), None, &[]).await;
    assert_eq!(status, StatusCode::OK, "{home}");
    assert!(!home.to_string().contains("leave_sole_holder"), "{home}");

    let exception = Uuid::parse_str(waiting[0]["links"][1]["id"].as_str().unwrap()).unwrap();
    let path = format!("/api/v1/approvals/leave_sole_holder:{exception}/sole-holder-review");
    for ((token, user), expected) in [
        (lead, StatusCode::FORBIDDEN),
        ((&second, second_id), StatusCode::OK),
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

/// A spent sole-holder exception, as the server records one, of `$2` for the request `$3`.
const EXCEPTION: &str = "INSERT INTO governed_exceptions (org_id, rule_code, risk, subject_type, subject_id, reason_code, fingerprint, \
        settings_snapshot, requested_by, step_up_assertion_id, status, fallback_kind, review_due_at, expires_at, consumed_at) \
     VALUES ($1, 'LEAVE_SOLE_HOLDER', 'HIGH', 'LEAVE_REQUEST', $3, 'SOLE_HOLDER', repeat('a', 64), '{}', $2, gen_random_uuid(), \
        'RECORDED', 'SOLE_HOLDER', now() + interval '14 days', now() + interval '1 day', now()) RETURNING id";

/// The runtime role reaches the approval of one's own leave: whoever calls it with whatever
/// arguments, it approves only what its own exception names.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_database_approves_ones_own_leave_only_on_that_requests_exception(owner: PgPool) {
    let w = world(owner).await;
    let own = w.request(&w.lead, "2026-07-06", "2026-07-06", None).await;
    let next = w.request(&w.lead, "2026-07-08", "2026-07-08", None).await;
    let member = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let uuid = |id: &str| Uuid::parse_str(id.trim_start_matches("leave:")).unwrap();
    let org = *OrgId::one().as_uuid();
    let lead = *account(&w, "TeamLead").await.as_uuid();
    let requester = *account(&w, "Requester").await.as_uuid();
    let rt = role_pool(&w.owner, "console_rt").await;
    let approve = async |tenant: Uuid, request: &str, decider: Uuid, exception: Uuid| {
        let mut tx = rt.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.current_org', $1::text, true)")
            .bind(tenant)
            .execute(&mut *tx)
            .await
            .unwrap();
        let outcome: Result<String, sqlx::Error> = sqlx::query_scalar(
            "SELECT hr_api.approve_leave_as_sole_holder($1, $2, $3, 1, $4, NULL, repeat('a', 32), repeat('b', 16))",
        )
        .bind(org)
        .bind(uuid(request))
        .bind(decider)
        .bind(exception)
        .fetch_one(&mut *tx)
        .await;
        if outcome.is_ok() {
            tx.commit().await.unwrap();
        }
        outcome.map_err(|error| error.as_database_error().unwrap().message().to_owned())
    };
    let recorded = async |by: Uuid, request: &str| -> Uuid {
        sqlx::query_scalar(EXCEPTION)
            .bind(org)
            .bind(by)
            .bind(uuid(request))
            .fetch_one(&w.owner)
            .await
            .unwrap()
    };
    let (mine, theirs) = (
        recorded(lead, &own).await,
        recorded(requester, &member).await,
    );
    let forbidden = Err("leave_decide.requester_forbidden".to_owned());
    for (case, tenant, request, decider, exception) in [
        ("no exception", org, &own, lead, Uuid::new_v4()),
        ("another request's", org, &next, lead, mine),
        ("somebody else's request", org, &member, lead, mine),
        ("no right to decide", org, &member, requester, theirs),
        ("another tenant", Uuid::new_v4(), &own, lead, mine),
    ] {
        assert_eq!(
            approve(tenant, request, decider, exception).await,
            forbidden,
            "{case}"
        );
    }
    for id in [&own, &next, &member] {
        assert_eq!(w.status(id).await, ("pending".into(), 0));
    }
    assert_eq!(approve(org, &own, lead, mine).await, Ok("decided".into()));
    assert_eq!(w.status(&own).await, ("approved".into(), 1));
}
