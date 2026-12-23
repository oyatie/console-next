// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The only holder of payroll approval approves a run they submitted from its approval
//! document: only by approving, only once they acknowledge it, only with a passkey step-up
//! bound to the offer, and only on the run and consent they read. Every refusal decides and
//! records nothing.
#[path = "support/approvals.rs"]
mod fixtures;
#[path = "../../test-support/org_change_fixtures.rs"]
mod grants;
#[path = "support/http.rs"]
mod http;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "../../test-support/person_fixtures.rs"]
mod people;

use ::http::StatusCode;
use console_kernel_core::{OrgId, UserId};
use console_platform_auth::{MobilePasskeyStepUpBinding, MobileStepUpActionKind};
use console_platform_test_support::soft_passkey::{SoftKey, passkey_service};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

struct Solo {
    pool: PgPool,
    org: Uuid,
    maker: UserId,
    run: Uuid,
    ctx: http::Ctx,
    key: SoftKey,
}

/// A run its submitter, the tenant's only holder of payroll approval, is offered alone.
async fn solo(pool: PgPool) -> Solo {
    let (org, maker) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    people::bind_user_to_distinct_person(&pool, maker).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), maker, None).await;
    let run = fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "December").await;
    fixtures::payroll_step(&pool, org, run, None).await;
    let ctx = fixtures::ctx(&pool, org, maker, &["SUPER_ADMIN"], None).await;
    let key = SoftKey::enroll(&pool, OrgId::from_uuid(org), maker).await;
    Solo {
        pool,
        org,
        maker,
        run,
        ctx,
        key,
    }
}

impl Solo {
    /// The document as read: its fingerprint and the sole-holder offer's payload hash.
    async fn read(&self) -> (Value, String) {
        let uri = format!("/api/v1/approvals/payroll_run:{}", self.run);
        let (status, doc) = self.ctx.call("GET", &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{doc}");
        let hash = doc["my_actions"]["sole_holder"]["payload_hash"]
            .as_str()
            .unwrap_or_else(|| panic!("no sole-holder offer: {doc}"))
            .to_owned();
        (doc["fingerprint"].clone(), hash)
    }

    /// A passkey step-up over `hash` on `object`, as the offer asks.
    async fn step_up(&mut self, object: Uuid, hash: &str) -> Value {
        let binding = MobilePasskeyStepUpBinding::bound(
            MobileStepUpActionKind::ExceptionDecide,
            object,
            hash.to_owned(),
        );
        let start = passkey_service()
            .start_mobile_step_up(&self.pool, *self.maker.as_uuid(), binding.clone())
            .await
            .unwrap();
        let mut challenge = serde_json::to_value(start.challenge).unwrap();
        challenge["publicKey"]["allowCredentials"] =
            json!([{"type": "public-key", "id": self.key.credential_id()}]);
        let credential = self.key.assert(&challenge).unwrap();
        json!({"binding": binding, "assertion": {"ceremony_id": start.ceremony_id, "credential": credential}})
    }

    async fn decide(&self, body: Value) -> (StatusCode, Value) {
        let uri = format!("/api/v1/approvals/payroll_run:{}/decision", self.run);
        self.ctx.call("POST", &uri, Some(body)).await
    }

    /// The run's status, its step's decision, and how many exceptions it holds.
    async fn state(&self) -> (String, String, i64) {
        sqlx::query_as(
            "SELECT r.status, s.decision, \
               (SELECT count(*) FROM governed_exceptions e WHERE e.org_id = r.org_id AND e.subject_id = r.id) \
             FROM payroll_draft_runs r JOIN payroll_run_approval_steps s ON s.run_id = r.id WHERE r.id = $1",
        )
        .bind(self.run)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }
}

fn approve(fingerprint: &Value, acknowledged: bool, step_up: Option<Value>) -> Value {
    let mut body = json!({"decision": "APPROVE", "seen_fingerprint": fingerprint, "opinion": "",
        "sole_holder_acknowledged": acknowledged});
    if let Some(step_up) = step_up {
        body["sole_holder_step_up"] = step_up;
    }
    body
}

fn code(body: &Value) -> Option<&str> {
    body["error"]["code"].as_str()
}

fn untouched() -> (String, String, i64) {
    ("SUBMITTED".into(), "PENDING".into(), 0)
}

/// Rejecting, approving without the acknowledgement, or approving without a step-up is
/// refused before any ceremony; the acknowledged, bound approval then goes through.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_only_holder_approves_only_acknowledged_and_stepped_up(pool: PgPool) {
    let mut w = solo(pool).await;
    let (fingerprint, hash) = w.read().await;

    let reject = json!({"decision": "REJECT", "seen_fingerprint": fingerprint, "opinion": "",
        "reason_code": "INSUFFICIENT_BASIS", "note": "basis"});
    let (status, body) = w.decide(reject).await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, Some("approval_decision_unavailable")),
        "{body}"
    );
    let proof = w.step_up(w.run, &hash).await;
    let (status, body) = w.decide(approve(&fingerprint, false, Some(proof))).await;
    assert_eq!(
        (status, code(&body)),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("acknowledge_sole_holder")
        ),
        "{body}"
    );
    let (status, body) = w.decide(approve(&fingerprint, true, None)).await;
    assert_eq!(
        (status, code(&body)),
        (
            StatusCode::PRECONDITION_REQUIRED,
            Some("passkey_step_up_required")
        ),
        "{body}"
    );
    assert_eq!(w.state().await, untouched());

    let proof = w.step_up(w.run, &hash).await;
    let (status, body) = w.decide(approve(&fingerprint, true, Some(proof))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(w.state().await, ("APPROVED".into(), "APPROVED".into(), 1));
}

/// A ceremony on another record fails; one over another payload, or over the offer the
/// consent has since moved from, is stale; a run changed since the read is refused before.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_proof_that_does_not_match_the_offer_records_nothing(pool: PgPool) {
    let mut w = solo(pool).await;
    let (fingerprint, hash) = w.read().await;

    let elsewhere = w.step_up(Uuid::new_v4(), &hash).await;
    let (status, body) = w.decide(approve(&fingerprint, true, Some(elsewhere))).await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::FORBIDDEN, Some("step_up_failed")),
        "{body}"
    );
    let other_payload = w.step_up(w.run, &"b".repeat(64)).await;
    let (status, body) = w
        .decide(approve(&fingerprint, true, Some(other_payload)))
        .await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, Some("lifecycle.refuse.stale_version")),
        "{body}"
    );
    // Someone new can read the run: the notice the consent named has moved under the same document.
    let reader = http::add_user(&w.pool, w.org, &["EXECUTIVE"]).await;
    people::bind_user_to_distinct_person(&w.pool, reader).await;
    pay_view::grant_pay_levels(&w.pool, OrgId::from_uuid(w.org), reader, &["view"]).await;
    let (moved, rehash) = w.read().await;
    assert_eq!(moved, fingerprint);
    assert_ne!(rehash, hash);
    let signed = w.step_up(w.run, &hash).await;
    let (status, body) = w.decide(approve(&fingerprint, true, Some(signed))).await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, Some("lifecycle.refuse.stale_version")),
        "{body}"
    );
    sqlx::query(
        "UPDATE payroll_draft_runs SET updated_at = updated_at + interval '1 second' WHERE id = $1",
    )
    .bind(w.run)
    .execute(&w.pool)
    .await
    .unwrap();
    let proof = w.step_up(w.run, &rehash).await;
    let (status, body) = w.decide(approve(&fingerprint, true, Some(proof))).await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, Some("approval_document_changed")),
        "{body}"
    );
    assert_eq!(w.state().await, untouched());
}
