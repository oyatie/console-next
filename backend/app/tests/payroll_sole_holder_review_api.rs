// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A payroll run approved by its only approver waits in the inbox of anyone else who could
//! decide it, until one of them records the review. The approver cannot clear it while
//! someone else could.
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
use console_kernel_core::OrgId;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

/// A run its maker approved alone on a spent sole-holder exception.
async fn approved_alone(pool: &PgPool, org: Uuid, maker: Uuid) -> Uuid {
    let run = fixtures::payroll_run(pool, org, maker, "SUBMITTED", "December payroll").await;
    fixtures::payroll_step(pool, org, run, None).await;
    let exception: Uuid = sqlx::query_scalar(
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
    .unwrap();
    sqlx::query(
        "UPDATE payroll_run_approval_steps SET decision='APPROVED', decided_by=$2, decided_at=now(), \
         sole_holder_exception_id=$3 WHERE run_id=$1",
    )
    .bind(run)
    .bind(maker)
    .bind(exception)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE payroll_draft_runs SET status='APPROVED', decided_by=$2, decided_at=now(), \
         sole_holder_exception_id=$3 WHERE id=$1",
    )
    .bind(run)
    .bind(maker)
    .bind(exception)
    .execute(pool)
    .await
    .unwrap();
    run
}

async fn reviews(ctx: &http::Ctx) -> Vec<String> {
    let (status, inbox) = ctx.call("GET", "/api/v1/me/action-inbox", None).await;
    assert_eq!(status, StatusCode::OK, "{inbox}");
    inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["kind"] == "payroll_sole_holder_review")
        .map(|item| {
            format!(
                "{}:{}",
                item["links"][0]["kind"].as_str().unwrap(),
                item["links"][0]["id"].as_str().unwrap()
            )
        })
        .collect()
}

async fn review(ctx: &http::Ctx, run: Uuid) -> (StatusCode, Value) {
    ctx.call(
        "POST",
        &format!("/api/v1/approvals/payroll_run:{run}/sole-holder-review"),
        None,
    )
    .await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_solo_payroll_approval_waits_for_someone_else_who_alone_can_clear_it(pool: PgPool) {
    let (org, maker, other) = fixtures::setup(&pool).await;
    for user in [maker, other] {
        pay_view::grant_manage(&pool, OrgId::from_uuid(org), user, None).await;
    }
    let run = approved_alone(&pool, org, *maker.as_uuid()).await;
    let reviewer = fixtures::ctx(&pool, org, other, &["EXECUTIVE"], None).await;
    let approver = fixtures::ctx(&pool, org, maker, &["SUPER_ADMIN"], None).await;

    assert_eq!(reviews(&reviewer).await, vec![format!("pay_run:{run}")]);
    assert_eq!(reviews(&approver).await, Vec::<String>::new());
    let (status, refused) = review(&approver, run).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    let (status, done) = review(&reviewer, run).await;
    assert_eq!(
        (status, done["status"].as_str()),
        (StatusCode::OK, Some("REVIEWED")),
        "{done}"
    );
    let (status, again) = review(&reviewer, run).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    let recorded: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'exception.review' \
           AND target_type = 'governed_exception'",
    )
    .bind(org)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(recorded, 1);
    assert_eq!(reviews(&reviewer).await, Vec::<String>::new());
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approver_alone_never_clears_their_own_review(pool: PgPool) {
    let (org, maker, _) = fixtures::setup(&pool).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), maker, None).await;
    let run = approved_alone(&pool, org, *maker.as_uuid()).await;
    let approver = fixtures::ctx(&pool, org, maker, &["SUPER_ADMIN"], None).await;
    assert_eq!(reviews(&approver).await, Vec::<String>::new());
    let (status, refused) = review(&approver, run).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let recorded: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'exception.review'",
    )
    .bind(org)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(recorded, 0);
}
