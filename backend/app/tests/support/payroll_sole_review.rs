// SPDX-License-Identifier: LicenseRef-Proprietary
//! A payroll run with an approval step decided alone, and the requests its reviewers send.
use super::{fixtures, http, pay_view, step_up};
use ::http::StatusCode;
use console_kernel_core::{OrgId, UserId};
use console_platform_auth::{MobilePasskeyStepUpBinding, MobileStepUpActionKind};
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

/// A run whose steps (role keys in order) were decided: the one at `solo_at` by `maker` alone
/// on an exception, the rest by `others`. Returns the exception.
pub async fn approved(
    pool: &PgPool,
    org: Uuid,
    (maker, others): (UserId, UserId),
    roles: &[&str],
    solo_at: usize,
) -> Uuid {
    let maker = *maker.as_uuid();
    let run = fixtures::payroll_run(pool, org, maker, "APPROVED", "December payroll").await;
    let solo = exception(pool, org, run, maker).await;
    for (order, role) in roles.iter().enumerate() {
        let (decider, receipt) = if order == solo_at {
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
pub async fn reviews(ctx: &http::Ctx) -> Vec<String> {
    let (status, inbox) = ctx.call("GET", "/api/v1/me/action-inbox", None).await;
    assert_eq!(status, StatusCode::OK, "{inbox}");
    inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["kind"] == "payroll_sole_holder_review")
        .map(|item| {
            let title = item["title"].as_str().unwrap();
            assert!(
                title.starts_with("Pay ") && title.ends_with(" · 2026-12"),
                "{item}"
            );
            item["id"].as_str().unwrap().to_owned()
        })
        .collect()
}

/// A passkey step-up `user` signs over `object`'s review.
pub async fn proof(
    keys: &mut step_up::Keys,
    pool: &PgPool,
    org: Uuid,
    (user, object): (UserId, Uuid),
) -> Value {
    let hash = hex::encode(Sha256::digest(REVIEW_PAYLOAD.as_bytes()));
    let binding =
        MobilePasskeyStepUpBinding::bound(MobileStepUpActionKind::ExceptionDecide, object, hash);
    keys.assert_json(pool, OrgId::from_uuid(org), user, binding)
        .await
}

pub async fn review(ctx: &http::Ctx, item: &str, step_up: Option<Value>) -> (StatusCode, Value) {
    let body = step_up.map_or_else(|| json!({}), |step_up| json!({ "step_up": step_up }));
    let path = format!("/api/v1/approvals/{item}/sole-holder-review");
    ctx.call("POST", &path, Some(body)).await
}

pub async fn recorded(pool: &PgPool, org: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'exception.review' \
           AND target_type = 'governed_exception'",
    )
    .bind(org)
    .fetch_one(pool)
    .await
    .unwrap()
}

pub async fn pay_levels(pool: &PgPool, org: Uuid, user: UserId, levels: &[&str]) {
    pay_view::grant_pay_levels(pool, OrgId::from_uuid(org), user, levels).await;
}
