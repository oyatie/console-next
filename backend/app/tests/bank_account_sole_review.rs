// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The review of a salary account its only Bank holder confirmed alone: only a holder of the
//! Bank edit grant the confirmation itself needs, as a person other than the confirmer, records
//! it, with a passkey step-up bound to the exception. Every refusal writes nothing.
#[path = "support/bank_entered.rs"]
mod entered;
#[path = "support/approvals.rs"]
mod fixtures;
#[path = "../../test-support/org_change_fixtures.rs"]
mod grants;
#[path = "../../crates/payroll/rest/tests/support/toggled_harness.rs"]
mod harness;
#[path = "support/http.rs"]
mod http;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "../../test-support/person_fixtures.rs"]
mod people;
#[path = "support/bank_sole.rs"]
mod sole;
#[path = "support/bank_step_up.rs"]
mod step_up;

use ::http::StatusCode;
use console_kernel_core::UserId;
use serde_json::{Value, json};
use sole::{code, review, world};
use sqlx::PgPool;
use uuid::Uuid;

/// A salary account its only Bank holder confirmed alone, and the exception that records it.
async fn confirmed(pool: PgPool) -> (sole::World, Uuid) {
    let mut w = world(pool).await;
    let (status, done) = {
        let web = w.web(w.hr).await;
        let offer = w.offer(&web).await;
        w.confirm_alone(&web, &offer["payload_hash"], true).await
    };
    assert_eq!(status, StatusCode::OK, "{done}");
    let exception = sqlx::query_scalar(
        "SELECT sole_holder_exception_id FROM employee_bank_accounts WHERE employee_id = $1",
    )
    .bind(w.employee)
    .fetch_one(&w.h.pool)
    .await
    .unwrap();
    (w, exception)
}

/// Accounts with every say over the person but Bank edit, as their place's payroll and org
/// approver: wider than the confirmation's grant, and still no reviewer of it.
async fn wider_manager(w: &sole::World) -> UserId {
    let manager = w.holder("bank-wider", &["view"], None).await;
    pay_view::grant_pay_levels(&w.h.pool, w.h.org, manager, &["view", "edit", "approve"]).await;
    grants::grant_org_approve(&w.h.pool, manager).await;
    manager
}

/// Only an independent holder of the confirmation's own grant, Bank edit at the place, is
/// offered the review.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_review_waits_only_in_an_independent_bank_editors_inbox(pool: PgPool) {
    let (w, exception) = confirmed(pool).await;
    let second = w.holder("bank-hr-2", &["view", "edit"], None).await;
    let other_account = w
        .holder("bank-hr-alt", &["view", "edit"], Some(w.person))
        .await;
    let unbound = w.h.user("bank-unbound").await;
    pay_view::grant_bank_levels(&w.h.pool, w.h.org, unbound, &["view", "edit"]).await;
    let manager = wider_manager(&w).await;

    let item = vec![json!([
        {"kind": "employee", "id": w.employee.to_string()},
        {"kind": "bank_account_confirm", "id": exception.to_string()},
    ])];
    assert_eq!(w.reviews(&w.inbox(second).await).await, item);
    for user in [w.hr, other_account, unbound, manager] {
        assert_eq!(w.reviews(&w.inbox(user).await).await, Vec::<Value>::new());
    }
}

/// The confirmer on any of their accounts, an account linked to no person and anyone without
/// Bank edit at the place are refused before any passkey is asked for, and nothing is written.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_confirmer_an_unlinked_account_and_a_wider_manager_are_refused(pool: PgPool) {
    let (w, exception) = confirmed(pool).await;
    let other_account = w
        .holder("bank-hr-alt", &["view", "edit"], Some(w.person))
        .await;
    let unbound = w.h.user("bank-unbound").await;
    pay_view::grant_bank_levels(&w.h.pool, w.h.org, unbound, &["view", "edit"]).await;
    let viewer = w.holder("bank-viewer", &["view"], None).await;
    let manager = wider_manager(&w).await;

    let own = "approvals.refuse.bank_sole_holder_review_own";
    let refusals = [
        (w.hr, StatusCode::FORBIDDEN, own),
        (other_account, StatusCode::FORBIDDEN, own),
        (
            unbound,
            StatusCode::FORBIDDEN,
            "approvals.refuse.identity_unbound",
        ),
        (viewer, StatusCode::NOT_FOUND, "not_found"),
        (manager, StatusCode::NOT_FOUND, "not_found"),
    ];
    for (user, status, refusal) in refusals {
        let (answered, body) = review(&w.inbox(user).await, exception, None).await;
        assert_eq!((answered, code(&body)), (status, refusal), "{body}");
        assert_eq!(w.reviewed(exception).await, 0);
    }
    let second = w.holder("bank-hr-2", &["view", "edit"], None).await;
    let unknown = review(&w.inbox(second).await, Uuid::new_v4(), None).await;
    assert_eq!(unknown.0, StatusCode::NOT_FOUND, "{}", unknown.1);
}

/// The review takes a passkey step-up bound to its exception: none answers 428, one bound
/// elsewhere 403, and a repeat after the review answers as done without a second ceremony.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_review_takes_a_passkey_bound_to_its_exception_once(pool: PgPool) {
    let (mut w, exception) = confirmed(pool).await;
    let second = w.holder("bank-hr-2", &["view", "edit"], None).await;
    let reviewer = w.inbox(second).await;

    // No body, sent as JSON or not, and an empty one each ask for the step-up.
    let path = format!("/api/v1/approvals/bank_account_confirm:{exception}/sole-holder-review");
    let bodyless = [
        reviewer.call("POST", &path, None).await,
        reviewer.raw("POST", &path, "text/plain", None, None).await,
        review(&reviewer, exception, None).await,
    ];
    for (status, unproved) in bodyless {
        assert_eq!(
            (status, code(&unproved)),
            (
                StatusCode::PRECONDITION_REQUIRED,
                "passkey_step_up_required"
            ),
            "{unproved}"
        );
    }
    let malformed = reviewer.call("POST", &path, Some(json!({"step": 1}))).await;
    assert!(malformed.0.is_client_error() && malformed.0 != StatusCode::PRECONDITION_REQUIRED);
    let untyped = (reviewer.raw("POST", &path, "text/plain", Some(b"{}".to_vec()), None)).await;
    assert_eq!(untyped.0, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(w.reviewed(exception).await, 0);
    let elsewhere = w.review_proof(second, Uuid::new_v4()).await;
    let (status, misbound) = review(&reviewer, exception, Some(elsewhere)).await;
    assert_eq!(
        (status, code(&misbound)),
        (StatusCode::FORBIDDEN, "step_up_failed"),
        "{misbound}"
    );
    assert_eq!(w.reviewed(exception).await, 0);

    let proof = w.review_proof(second, exception).await;
    let (status, reviewed) = review(&reviewer, exception, Some(proof)).await;
    assert_eq!(
        (status, reviewed["status"].as_str()),
        (StatusCode::OK, Some("REVIEWED")),
        "{reviewed}"
    );
    let (status, again) = review(&reviewer, exception, None).await;
    assert_eq!(
        (status, again["status"].as_str()),
        (StatusCode::OK, Some("REVIEWED")),
        "{again}"
    );
    assert_eq!(w.reviewed(exception).await, 1);
    assert_eq!(w.reviews(&reviewer).await, Vec::<Value>::new());
}
