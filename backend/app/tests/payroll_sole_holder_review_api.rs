// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A payroll approval step its maker approved alone waits, by its exception, in the inbox of
//! anyone else who could decide that step, until one of them records the review with a
//! passkey step-up. The approver never clears it, and neither does an account not linked to
//! its person or a run manager the step's grant leaves out.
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
#[path = "support/payroll_sole_review.rs"]
mod solo;
#[path = "support/bank_step_up.rs"]
mod step_up;

use ::http::StatusCode;
use console_kernel_core::OrgId;
use serde_json::json;
use solo::{approved, pay_levels, proof, recorded, review, reviews};
use sqlx::PgPool;
use uuid::Uuid;

/// The review of an earlier step's solo approval is found and recorded by its exception, as
/// the inbox names it; the run's own decision recorded none.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_earlier_steps_solo_approval_is_reviewed_by_its_exception(pool: PgPool) {
    let (org, maker, other) = fixtures::setup(&pool).await;
    for user in [maker, other] {
        pay_view::grant_manage(&pool, OrgId::from_uuid(org), user, None).await;
    }
    let roles = ["payroll_run_manage", "payroll_run_manage"];
    let solo = approved(&pool, org, (maker, other), &roles, 0).await;
    let item = format!("sole_holder_review:{solo}");
    let reviewer = fixtures::ctx(&pool, org, other, &["EXECUTIVE"], None).await;
    let mut keys = step_up::Keys::new();
    assert_eq!(reviews(&reviewer).await, std::slice::from_ref(&item));

    let signed = proof(&mut keys, &pool, org, (other, solo)).await;
    let (status, done) = review(&reviewer, &item, Some(signed.clone())).await;
    assert_eq!(
        (status, done["status"].as_str()),
        (StatusCode::OK, Some("REVIEWED")),
        "{done}"
    );
    // A repeat answers as done, without spending another passkey ceremony.
    let (status, again) = review(&reviewer, &item, Some(signed)).await;
    assert_eq!(
        (status, &again["status"]),
        (StatusCode::OK, &json!("REVIEWED")),
        "{again}"
    );
    assert_eq!(recorded(&pool, org).await, 1);
    assert_eq!(reviews(&reviewer).await, Vec::<String>::new());
}

/// Only someone who could decide the step, as a person other than its approver, may review
/// it, and only with a passkey step-up bound to the exception.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_an_independent_holder_of_the_steps_grant_reviews_it(pool: PgPool) {
    let (org, maker, reviewer_user) = fixtures::setup(&pool).await;
    let unlinked = http::add_user(&pool, org, &["EXECUTIVE"]).await;
    let manager = http::add_user(&pool, org, &["EXECUTIVE"]).await;
    people::bind_user_to_distinct_person(&pool, manager).await;
    for user in [maker, reviewer_user, unlinked] {
        pay_levels(&pool, org, user, &["view", "edit", "approve"]).await;
    }
    pay_levels(&pool, org, manager, &["view", "edit"]).await;
    let solo = approved(&pool, org, (maker, reviewer_user), &["pay::approve"], 0).await;
    let item = format!("sole_holder_review:{solo}");
    let approver = fixtures::ctx(&pool, org, maker, &["SUPER_ADMIN"], None).await;
    let second_account = fixtures::ctx(&pool, org, unlinked, &["EXECUTIVE"], None).await;
    let run_manager = fixtures::ctx(&pool, org, manager, &["EXECUTIVE"], None).await;
    let reviewer = fixtures::ctx(&pool, org, reviewer_user, &["EXECUTIVE"], None).await;
    let mut keys = step_up::Keys::new();

    for refused in [&approver, &second_account, &run_manager] {
        assert_eq!(reviews(refused).await, Vec::<String>::new());
    }
    assert_eq!(reviews(&reviewer).await, std::slice::from_ref(&item));

    let (status, own) = review(&approver, &item, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{own}");
    assert_eq!(
        own["error"]["code"],
        "approvals.refuse.sole_holder_review_own"
    );
    let (status, unbound) = review(&second_account, &item, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{unbound}");
    assert_eq!(unbound["error"]["code"], "payroll.refuse.identity_unbound");
    // No say over the step: answered as if there were nothing to review.
    let (status, unseen) = review(&run_manager, &item, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{unseen}");
    let unknown = format!("sole_holder_review:{}", Uuid::new_v4());
    for missing in [unknown, format!("payroll_run:{solo}")] {
        let (status, body) = review(&reviewer, &missing, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{missing}: {body}");
    }

    // No body, sent as JSON or not, and an empty one each ask for the step-up.
    let path = format!("/api/v1/approvals/{item}/sole-holder-review");
    for (status, unproved) in [
        reviewer.call("POST", &path, None).await,
        reviewer.raw("POST", &path, "text/plain", None, None).await,
        review(&reviewer, &item, None).await,
    ] {
        assert_eq!(status, StatusCode::PRECONDITION_REQUIRED, "{unproved}");
        assert_eq!(unproved["error"]["code"], "passkey_step_up_required");
    }
    let elsewhere = proof(&mut keys, &pool, org, (reviewer_user, Uuid::new_v4())).await;
    let (status, misbound) = review(&reviewer, &item, Some(elsewhere)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{misbound}");
    assert_eq!(misbound["error"]["code"], "step_up_failed");
    assert_eq!(recorded(&pool, org).await, 0);

    let signed = proof(&mut keys, &pool, org, (reviewer_user, solo)).await;
    let (status, done) = review(&reviewer, &item, Some(signed)).await;
    assert_eq!(
        (status, &done["status"]),
        (StatusCode::OK, &json!("REVIEWED")),
        "{done}"
    );
    assert_eq!(recorded(&pool, org).await, 1);
}

/// The run's submitter, barred from deciding its steps, has no say over a step another approver
/// decided alone: nor has any account of the same person. Someone independent of both still
/// reviews it, even once the run is withdrawn and submitted again by them: the approval is of
/// the earlier submission.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_runs_submitter_never_reviews_its_solo_approval(pool: PgPool) {
    let (org, maker, reviewer_user) = fixtures::setup(&pool).await;
    let submitter = http::add_user(&pool, org, &["EXECUTIVE"]).await;
    let (_, person) = people::bind_user_to_distinct_person(&pool, submitter).await;
    let twin = http::add_user(&pool, org, &["EXECUTIVE"]).await;
    people::bind_user_to_person(&pool, twin, person).await;
    for user in [maker, reviewer_user, submitter, twin] {
        pay_view::grant_manage(&pool, OrgId::from_uuid(org), user, None).await;
    }
    let solo = approved(
        &pool,
        org,
        (maker, reviewer_user),
        &["payroll_run_manage"],
        0,
    )
    .await;
    sqlx::query(
        "UPDATE payroll_draft_runs r SET submitted_by = $2 FROM governed_exceptions e \
         WHERE e.id = $1 AND r.org_id = e.org_id AND r.id = e.subject_id",
    )
    .bind(solo)
    .bind(*submitter.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let item = format!("sole_holder_review:{solo}");
    for user in [submitter, twin] {
        let party = fixtures::ctx(&pool, org, user, &["EXECUTIVE"], None).await;
        assert_eq!(reviews(&party).await, Vec::<String>::new());
        let (status, unseen) = review(&party, &item, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{unseen}");
    }
    let reviewer = fixtures::ctx(&pool, org, reviewer_user, &["EXECUTIVE"], None).await;
    assert_eq!(reviews(&reviewer).await, std::slice::from_ref(&item));

    sqlx::query(
        "WITH run AS (UPDATE payroll_draft_runs r SET submitted_by = $3 FROM governed_exceptions e \
           WHERE e.id = $2 AND r.org_id = e.org_id AND r.id = e.subject_id RETURNING r.id), \
         round AS (INSERT INTO payroll_run_approval_steps (org_id, run_id, round, step_order, role_key) \
           SELECT $1, id, 2, 1, 'payroll_run_manage' FROM run) \
         INSERT INTO audit_events (org_id, actor, action, target_type, target_id, trace_id, span_id, occurred_at) \
         SELECT $1, $4, 'payroll_run.submit', 'payroll_draft_run', id::text, repeat('0', 32), repeat('0', 16), \
           now() - interval '1 minute' FROM run",
    )
    .bind(org)
    .bind(solo)
    .bind(*reviewer_user.as_uuid())
    .bind(*submitter.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(reviews(&reviewer).await, std::slice::from_ref(&item));
    let party = fixtures::ctx(&pool, org, submitter, &["EXECUTIVE"], None).await;
    assert_eq!(review(&party, &item, None).await.0, StatusCode::NOT_FOUND);
}

/// An approver whose account loses its person link after approving alone leaves the review
/// waiting in the inbox of whoever could decide the step; recording it is refused for the
/// approver's link, not the reviewer's.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approver_no_longer_linked_leaves_the_review_waiting_for_their_link(pool: PgPool) {
    let (org, maker, reviewer_user) = fixtures::setup(&pool).await;
    for user in [maker, reviewer_user] {
        pay_view::grant_manage(&pool, OrgId::from_uuid(org), user, None).await;
    }
    let solo = approved(
        &pool,
        org,
        (maker, reviewer_user),
        &["payroll_run_manage"],
        0,
    )
    .await;
    sqlx::query(
        "INSERT INTO person_binding_reviews (org_id, subject_kind, subject_id, reason, evidence) \
         VALUES ($1, 'ACCOUNT', $2, 'NUMBER_BIRTH_AMBIGUOUS', '{}')",
    )
    .bind(org)
    .bind(*maker.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let item = format!("sole_holder_review:{solo}");
    let reviewer = fixtures::ctx(&pool, org, reviewer_user, &["EXECUTIVE"], None).await;
    assert_eq!(reviews(&reviewer).await, std::slice::from_ref(&item));
    let (status, refused) = review(&reviewer, &item, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let code = "approvals.refuse.sole_holder_review_unbound";
    assert_eq!(refused["error"]["code"], code);
    assert_eq!(recorded(&pool, org).await, 0);
}

/// Whoever decided an earlier step of the round could not decide the step approved alone, so
/// has no say over its review; someone who could still records it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_earlier_steps_decider_never_reviews_a_later_solo_approval(pool: PgPool) {
    let (org, maker, earlier) = fixtures::setup(&pool).await;
    let reviewer_user = http::add_user(&pool, org, &["EXECUTIVE"]).await;
    people::bind_user_to_distinct_person(&pool, reviewer_user).await;
    for user in [maker, earlier, reviewer_user] {
        pay_view::grant_manage(&pool, OrgId::from_uuid(org), user, None).await;
    }
    let roles = ["payroll_run_manage", "payroll_run_manage"];
    let solo = approved(&pool, org, (maker, earlier), &roles, 1).await;
    let item = format!("sole_holder_review:{solo}");
    let party = fixtures::ctx(&pool, org, earlier, &["EXECUTIVE"], None).await;
    assert_eq!(reviews(&party).await, Vec::<String>::new());
    assert_eq!(review(&party, &item, None).await.0, StatusCode::NOT_FOUND);
    let reviewer = fixtures::ctx(&pool, org, reviewer_user, &["EXECUTIVE"], None).await;
    assert_eq!(reviews(&reviewer).await, std::slice::from_ref(&item));
}
