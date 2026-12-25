// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Whose authority decides a payroll approval step: a step that names a grant
//! is decided only by a holder of that grant, a deactivated delegator lends
//! nothing and breaks nothing, and delegation windows follow the KST calendar
//! whatever the database session's time zone.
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
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

async fn bound_user(pool: &PgPool, org: Uuid, roles: &[&str]) -> UserId {
    let user = http::add_user(pool, org, roles).await;
    people::bind_user_to_distinct_person(pool, user).await;
    user
}

/// One pending APPROVE step on `run` with `role_key`, named to `assigned` or open.
async fn step(pool: &PgPool, org: Uuid, run: Uuid, role_key: &str, assigned: Option<Uuid>) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO payroll_run_approval_steps \
         (org_id, run_id, round, step_order, step_kind, role_key, assigned_user_id) \
         VALUES ($1, $2, 1, 1, 'APPROVE', $3, $4) RETURNING id",
    )
    .bind(org)
    .bind(run)
    .bind(role_key)
    .bind(assigned)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn decision_of(pool: &PgPool, step: Uuid) -> (String, Option<Uuid>, Option<Uuid>) {
    sqlx::query_as(
        "SELECT decision, decided_by, acted_as_delegate_for FROM payroll_run_approval_steps WHERE id = $1",
    )
    .bind(step)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn approve_natively(
    pool: &PgPool,
    org: Uuid,
    ctx: &http::Ctx,
    run: Uuid,
) -> (StatusCode, serde_json::Value) {
    let version = fixtures::run_version(pool, org, run).await;
    ctx.call(
        "POST",
        &format!("/api/v1/payroll/runs/{run}/decision"),
        Some(json!({ "decision": "APPROVE", "expected_version": version })),
    )
    .await
}

/// A delegation from `from` to `to` over KST days `today + starts ..= today + ends`.
async fn delegate_on_kst_days(pool: &PgPool, org: Uuid, from: Uuid, to: Uuid, days: (i32, i32)) {
    sqlx::query(
        "INSERT INTO approval_delegations \
         (org_id, delegator_user_id, delegate_user_id, doc_classes, valid_from, valid_to, reason, created_by) \
         SELECT $1, $2, $3, NULL, k.today + $4, k.today + $5, 'leave', $2 \
         FROM (SELECT (now() AT TIME ZONE 'Asia/Seoul')::date AS today) k",
    )
    .bind(org)
    .bind(from)
    .bind(to)
    .bind(days.0)
    .bind(days.1)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_step_naming_a_grant_is_decided_only_by_a_holder_of_that_grant(pool: PgPool) {
    let (org, maker, clerk) = fixtures::setup(&pool).await;
    let tenant = OrgId::from_uuid(org);
    pay_view::grant_manage(&pool, tenant, maker, None).await;
    pay_view::grant_manage(&pool, tenant, clerk, None).await;
    let approver = bound_user(&pool, org, &["EXECUTIVE"]).await;
    pay_view::grant_pay_levels(&pool, tenant, approver, &["view", "edit", "approve"]).await;
    let run = fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "Finance").await;
    let step_id = step(&pool, org, run, "pay::approve", None).await;

    // A payroll editor without pay::approve is not offered the step and is
    // refused on both decision paths, writing nothing. The inbox decision is
    // posted with the fingerprint the approver sees, so only authority refuses it.
    let approver_ctx = fixtures::ctx(&pool, org, approver, &["EXECUTIVE"], None).await;
    let uri = format!("/api/v1/approvals/payroll_run:{run}");
    let (status, seen) = approver_ctx.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{seen}");
    let ctx = fixtures::ctx(&pool, org, clerk, &["EXECUTIVE"], None).await;
    assert!(fixtures::pending_payroll(&ctx).await.is_empty());
    let (status, body) = approve_natively(&pool, org, &ctx, run).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let approve =
        json!({ "decision": "APPROVE", "seen_fingerprint": seen["fingerprint"], "opinion": "" });
    let (status, body) = ctx
        .call("POST", &format!("{uri}/decision"), Some(approve))
        .await;
    assert_eq!(
        (status, body["error"]["code"].as_str()),
        (StatusCode::NOT_FOUND, Some("not_found")),
        "{body}"
    );
    assert_eq!(
        decision_of(&pool, step_id).await,
        ("PENDING".to_owned(), None, None)
    );

    let ctx = fixtures::ctx(&pool, org, approver, &["EXECUTIVE"], None).await;
    assert_eq!(
        fixtures::pending_payroll(&ctx).await,
        vec![format!("payroll_run:{run}")]
    );
    let (status, body) = fixtures::approve_in_inbox(&ctx, run).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        decision_of(&pool, step_id).await,
        ("APPROVED".to_owned(), Some(*approver.as_uuid()), None)
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_deactivated_delegator_lends_no_authority_and_breaks_no_inbox(pool: PgPool) {
    let (org, maker, present) = fixtures::setup(&pool).await;
    let tenant = OrgId::from_uuid(org);
    pay_view::grant_manage(&pool, tenant, maker, None).await;
    pay_view::grant_manage(&pool, tenant, present, None).await;
    let gone = bound_user(&pool, org, &["EXECUTIVE"]).await;
    pay_view::grant_manage(&pool, tenant, gone, None).await;
    let cover = bound_user(&pool, org, &["MEMBER"]).await;
    let run = fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "Cover").await;
    let step_id = fixtures::payroll_step(&pool, org, run, None).await;
    fixtures::delegate(&pool, org, *present.as_uuid(), *cover.as_uuid()).await;
    // The newest delegation, so it is tried first.
    fixtures::delegate(&pool, org, *gone.as_uuid(), *cover.as_uuid()).await;
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(gone.as_uuid())
        .execute(&pool)
        .await
        .unwrap();

    let ctx = fixtures::ctx(&pool, org, cover, &["MEMBER"], None).await;
    let (status, body) = ctx.call("GET", "/api/v1/approvals?box=pending", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        fixtures::pending_payroll(&ctx).await,
        vec![format!("payroll_run:{run}")]
    );
    let (status, body) = fixtures::approve_in_inbox(&ctx, run).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        decision_of(&pool, step_id).await,
        (
            "APPROVED".to_owned(),
            Some(*cover.as_uuid()),
            Some(*present.as_uuid())
        )
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn payroll_delegations_follow_the_kst_calendar_in_any_session_zone(pool: PgPool) {
    let (org, maker, ended) = fixtures::setup(&pool).await;
    let tenant = OrgId::from_uuid(org);
    pay_view::grant_manage(&pool, tenant, maker, None).await;
    pay_view::grant_manage(&pool, tenant, ended, None).await;
    let upcoming = bound_user(&pool, org, &["EXECUTIVE"]).await;
    pay_view::grant_manage(&pool, tenant, upcoming, None).await;
    // Offered only through a delegation: no payroll authority of their own.
    let reader = bound_user(&pool, org, &["MEMBER"]).await;
    // Decides on their own authority, or for a named holder by delegation.
    let decider = bound_user(&pool, org, &["EXECUTIVE"]).await;
    pay_view::grant_manage(&pool, tenant, decider, None).await;
    for to in [reader, decider] {
        delegate_on_kst_days(&pool, org, *ended.as_uuid(), *to.as_uuid(), (-5, -1)).await;
        delegate_on_kst_days(&pool, org, *upcoming.as_uuid(), *to.as_uuid(), (1, 5)).await;
    }
    let open = fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "Open").await;
    fixtures::payroll_step(&pool, org, open, None).await;
    let mut named = Vec::new();
    for (holder, label) in [(ended, "Ended holder"), (upcoming, "Upcoming holder")] {
        let run = fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", label).await;
        named.push((
            run,
            fixtures::payroll_step(&pool, org, run, Some(*holder.as_uuid())).await,
        ));
    }

    // A session dated a day behind KST, and one a day ahead, cover every hour.
    for zone in ["SET TIME ZONE 'Etc/GMT+12'", "SET TIME ZONE 'Etc/GMT-14'"] {
        let ctx = fixtures::ctx(&pool, org, reader, &["MEMBER"], Some(zone)).await;
        assert!(
            fixtures::pending_payroll(&ctx).await.is_empty(),
            "a delegation outside its KST days offered a run under {zone}"
        );
        let ctx = fixtures::ctx(&pool, org, decider, &["EXECUTIVE"], Some(zone)).await;
        for (run, step_id) in &named {
            let (status, body) = approve_natively(&pool, org, &ctx, *run).await;
            assert_eq!(status, StatusCode::CONFLICT, "{zone}: {body}");
            assert_eq!(decision_of(&pool, *step_id).await.0, "PENDING", "{zone}");
        }
    }
}
