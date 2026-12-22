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

use ::http::StatusCode;
use console_kernel_core::{OrgId, UserId};
use console_platform_auth::{MobilePasskeyStepUpBinding, MobileStepUpActionKind};
use console_platform_test_support::soft_passkey::{SoftKey, passkey_service};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

/// What a reviewer's passkey signs, bound to the exception it reviews.
const REVIEW_PAYLOAD: &str = r#"{"acknowledged":true}"#;

/// A consumed sole-holder exception `maker` recorded on `run`.
async fn exception(pool: &PgPool, org: Uuid, run: Uuid, maker: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO governed_exceptions (org_id,rule_code,risk,subject_type,subject_id,reason_code,fingerprint, \
           settings_snapshot,requested_by,step_up_assertion_id,status,fallback_kind,review_due_at,expires_at,consumed_at) \
         VALUES ($1,'PAYROLL_RUN_SOLE_HOLDER','HIGH','PAYROLL_RUN',$2,'SOLE_HOLDER',repeat('a',64),'{}'::jsonb,$3, \
           gen_random_uuid(),'RECORDED','SOLE_HOLDER',now()+interval '30 days',now()+interval '14 days',now()) RETURNING id",
    )
    .bind(org)
    .bind(run)
    .bind(maker)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A run whose steps (role keys in order) were decided: the first by `maker` alone on an
/// exception, the rest by `others`. Returns the exception.
async fn approved(pool: &PgPool, org: Uuid, maker: UserId, roles: &[&str], others: UserId) -> Uuid {
    let maker = *maker.as_uuid();
    let run = fixtures::payroll_run(pool, org, maker, "APPROVED", "December payroll").await;
    let solo = exception(pool, org, run, maker).await;
    for (order, role) in roles.iter().enumerate() {
        let (decider, receipt) = if order == 0 {
            (maker, Some(solo))
        } else {
            (*others.as_uuid(), None)
        };
        sqlx::query(
            "INSERT INTO payroll_run_approval_steps \
             (org_id, run_id, round, step_order, step_kind, role_key, decision, decided_by, decided_at, sole_holder_exception_id) \
             VALUES ($1, $2, 1, $3, 'APPROVE', $4, 'APPROVED', $5, now(), $6)",
        )
        .bind(org)
        .bind(run)
        .bind(i16::try_from(order + 1).unwrap())
        .bind(*role)
        .bind(decider)
        .bind(receipt)
        .execute(pool)
        .await
        .unwrap();
    }
    solo
}

/// The review items `ctx` is offered, by item id.
async fn reviews(ctx: &http::Ctx) -> Vec<String> {
    let (status, inbox) = ctx.call("GET", "/api/v1/me/action-inbox", None).await;
    assert_eq!(status, StatusCode::OK, "{inbox}");
    inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["kind"] == "payroll_sole_holder_review")
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

/// A passkey step-up `user` signs over `object`'s review.
async fn step_up(pool: &PgPool, user: UserId, key: &mut SoftKey, object: Uuid) -> Value {
    let hash = hex::encode(Sha256::digest(REVIEW_PAYLOAD.as_bytes()));
    let binding =
        MobilePasskeyStepUpBinding::bound(MobileStepUpActionKind::ExceptionDecide, object, hash);
    let start = passkey_service()
        .start_mobile_step_up(pool, *user.as_uuid(), binding.clone())
        .await
        .unwrap();
    let mut challenge = serde_json::to_value(start.challenge).unwrap();
    challenge["publicKey"]["allowCredentials"] =
        json!([{"type": "public-key", "id": key.credential_id()}]);
    let credential = key.assert(&challenge).unwrap();
    json!({"binding": binding, "assertion": {"ceremony_id": start.ceremony_id, "credential": credential}})
}

async fn review(ctx: &http::Ctx, item: &str, step_up: Option<Value>) -> (StatusCode, Value) {
    let body = step_up.map_or_else(|| json!({}), |step_up| json!({ "step_up": step_up }));
    let path = format!("/api/v1/approvals/{item}/sole-holder-review");
    ctx.call("POST", &path, Some(body)).await
}

async fn recorded(pool: &PgPool, org: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'exception.review' \
           AND target_type = 'governed_exception'",
    )
    .bind(org)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn pay_levels(pool: &PgPool, org: Uuid, user: UserId, levels: &[&str]) {
    pay_view::grant_pay_levels(pool, OrgId::from_uuid(org), user, levels).await;
}

/// The review of an earlier step's solo approval is found and recorded by its exception, as
/// the inbox names it; the run's own decision recorded none.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_earlier_steps_solo_approval_is_reviewed_by_its_exception(pool: PgPool) {
    let (org, maker, other) = fixtures::setup(&pool).await;
    for user in [maker, other] {
        pay_view::grant_manage(&pool, OrgId::from_uuid(org), user, None).await;
    }
    let roles = ["payroll_run_manage", "payroll_run_manage"];
    let solo = approved(&pool, org, maker, &roles, other).await;
    let item = format!("sole_holder_review:{solo}");
    let reviewer = fixtures::ctx(&pool, org, other, &["EXECUTIVE"], None).await;
    let mut key = SoftKey::enroll(&pool, OrgId::from_uuid(org), other).await;
    assert_eq!(reviews(&reviewer).await, std::slice::from_ref(&item));

    let proof = step_up(&pool, other, &mut key, solo).await;
    let (status, done) = review(&reviewer, &item, Some(proof.clone())).await;
    assert_eq!(
        (status, done["status"].as_str()),
        (StatusCode::OK, Some("REVIEWED")),
        "{done}"
    );
    // A repeat answers as done, without spending another passkey ceremony.
    let (status, again) = review(&reviewer, &item, Some(proof)).await;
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
    let solo = approved(&pool, org, maker, &["pay::approve"], reviewer_user).await;
    let item = format!("sole_holder_review:{solo}");
    let approver = fixtures::ctx(&pool, org, maker, &["SUPER_ADMIN"], None).await;
    let second_account = fixtures::ctx(&pool, org, unlinked, &["EXECUTIVE"], None).await;
    let run_manager = fixtures::ctx(&pool, org, manager, &["EXECUTIVE"], None).await;
    let reviewer = fixtures::ctx(&pool, org, reviewer_user, &["EXECUTIVE"], None).await;
    let mut key = SoftKey::enroll(&pool, OrgId::from_uuid(org), reviewer_user).await;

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

    let (status, unproved) = review(&reviewer, &item, None).await;
    assert_eq!(status, StatusCode::PRECONDITION_REQUIRED, "{unproved}");
    assert_eq!(unproved["error"]["code"], "passkey_step_up_required");
    let elsewhere = step_up(&pool, reviewer_user, &mut key, Uuid::new_v4()).await;
    let (status, misbound) = review(&reviewer, &item, Some(elsewhere)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{misbound}");
    assert_eq!(misbound["error"]["code"], "step_up_failed");
    assert_eq!(recorded(&pool, org).await, 0);

    let proof = step_up(&pool, reviewer_user, &mut key, solo).await;
    let (status, done) = review(&reviewer, &item, Some(proof)).await;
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
    let solo = approved(&pool, org, maker, &["payroll_run_manage"], reviewer_user).await;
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
    let solo = approved(&pool, org, maker, &["payroll_run_manage"], reviewer_user).await;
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
    assert_eq!(
        (status, refused["error"]["code"].as_str()),
        (
            StatusCode::FORBIDDEN,
            Some("approvals.refuse.sole_holder_review_unbound")
        ),
        "{refused}"
    );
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
    let solo = approved(&pool, org, maker, &roles, earlier).await;
    // The solo approval becomes the later step, after the one `earlier` decided.
    for (from, to) in [(1, 3), (2, 1)] {
        sqlx::query(
            "UPDATE payroll_run_approval_steps s SET step_order = $3 FROM governed_exceptions e \
             WHERE e.id = $1 AND s.run_id = e.subject_id AND s.step_order = $2",
        )
        .bind(solo)
        .bind(from)
        .bind(to)
        .execute(&pool)
        .await
        .unwrap();
    }
    let item = format!("sole_holder_review:{solo}");
    let party = fixtures::ctx(&pool, org, earlier, &["EXECUTIVE"], None).await;
    assert_eq!(reviews(&party).await, Vec::<String>::new());
    assert_eq!(review(&party, &item, None).await.0, StatusCode::NOT_FOUND);
    let reviewer = fixtures::ctx(&pool, org, reviewer_user, &["EXECUTIVE"], None).await;
    assert_eq!(reviews(&reviewer).await, std::slice::from_ref(&item));
}
