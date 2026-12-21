// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Payroll authority scoped to one legal entity works in the approval inbox:
//! its holder sees and decides runs inside the scope and never sees runs
//! outside it, and a delegation from a scoped holder reaches only as far as
//! that holder's own scope.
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
use sqlx::PgPool;
use uuid::Uuid;

/// Two submitted runs in different legal entities, each with an open approval step.
async fn runs_in_two_entities(pool: &PgPool, org: Uuid, maker: Uuid) -> (Uuid, Uuid) {
    let inside = fixtures::payroll_run(pool, org, maker, "SUBMITTED", "Inside").await;
    let outside = fixtures::payroll_run(pool, org, maker, "SUBMITTED", "Outside").await;
    for run in [inside, outside] {
        fixtures::payroll_step(pool, org, run, None).await;
    }
    (inside, outside)
}

async fn decided_for(pool: &PgPool, run: Uuid) -> (String, Option<Uuid>) {
    sqlx::query_as(
        "SELECT r.status, s.acted_as_delegate_for FROM payroll_draft_runs r \
         JOIN payroll_run_approval_steps s ON s.run_id = r.id WHERE r.id = $1",
    )
    .bind(run)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn expect_outside_unseen(ctx: &http::Ctx, outside: Uuid) {
    let (status, body) = ctx
        .call(
            "GET",
            &format!("/api/v1/approvals/payroll_run:{outside}"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_holder_scoped_to_one_entity_sees_and_decides_its_runs_and_never_sees_another(
    pool: PgPool,
) {
    let (org, maker, holder) = fixtures::setup(&pool).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), maker, None).await;
    let (inside, outside) = runs_in_two_entities(&pool, org, *maker.as_uuid()).await;
    let entity = fixtures::run_entity(&pool, inside).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), holder, Some(entity)).await;

    let ctx = fixtures::ctx(&pool, org, holder, &["EXECUTIVE"], None).await;
    assert_eq!(
        fixtures::pending_payroll(&ctx).await,
        vec![format!("payroll_run:{inside}")]
    );
    expect_outside_unseen(&ctx, outside).await;
    let (status, decided) = fixtures::approve_in_inbox(&ctx, inside).await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    assert_eq!(
        decided_for(&pool, inside).await,
        ("APPROVED".to_owned(), None)
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn losing_coverage_after_opening_a_document_blocks_the_whole_decision(pool: PgPool) {
    let (org, maker, holder) = fixtures::setup(&pool).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), maker, None).await;
    let (run, _) = runs_in_two_entities(&pool, org, *maker.as_uuid()).await;
    let entity = fixtures::run_entity(&pool, run).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), holder, Some(entity)).await;
    let ctx = fixtures::ctx(&pool, org, holder, &["EXECUTIVE"], None).await;
    let uri = format!("/api/v1/approvals/payroll_run:{run}");
    let (status, document) = ctx.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{document}");

    // A line without a resolvable current assignment must never silently disappear
    // from the set for which the approver is taking responsibility.
    sqlx::query(
        "INSERT INTO payroll_draft_lines (org_id, run_id, employee_source_key, employee_display_name,
         employee_company, gross_pay_source_present, net_pay_source_present, bank_account_registered,
         nts_tax_row_status, calculation_status, legal_entity_id)
         VALUES ($1, $2, 'missing', 'Unresolved', 'Synthetic Co.', true, true, true,
                 'VERIFIED_SOURCE_ROW', 'READY_FOR_REVIEW', $3)",
    )
    .bind(org)
    .bind(run)
    .bind(entity)
    .execute(&pool)
    .await
    .unwrap();
    assert!(fixtures::pending_payroll(&ctx).await.is_empty());
    expect_outside_unseen(&ctx, run).await;
    let decision = serde_json::json!({
        "decision": "APPROVE", "seen_fingerprint": document["fingerprint"], "opinion": ""
    });
    let (status, body) = ctx
        .call("POST", &format!("{uri}/decision"), Some(decision))
        .await;
    assert!(
        matches!(status, StatusCode::NOT_FOUND | StatusCode::FORBIDDEN),
        "{status} {body}"
    );
    assert_eq!(decided_for(&pool, run).await, ("SUBMITTED".into(), None));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scoped_delegators_delegation_counts_only_inside_the_delegators_scope(pool: PgPool) {
    let (org, maker, delegator) = fixtures::setup(&pool).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), maker, None).await;
    let (inside, outside) = runs_in_two_entities(&pool, org, *maker.as_uuid()).await;
    let entity = fixtures::run_entity(&pool, inside).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), delegator, Some(entity)).await;
    let delegate = http::add_user(&pool, org, &["MEMBER"]).await;
    people::bind_user_to_distinct_person(&pool, delegate).await;
    fixtures::delegate(&pool, org, *delegator.as_uuid(), *delegate.as_uuid()).await;

    let ctx = fixtures::ctx(&pool, org, delegate, &["MEMBER"], None).await;
    assert_eq!(
        fixtures::pending_payroll(&ctx).await,
        vec![format!("payroll_run:{inside}")]
    );
    expect_outside_unseen(&ctx, outside).await;
    let (status, decided) = fixtures::approve_in_inbox(&ctx, inside).await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    assert_eq!(
        decided_for(&pool, inside).await,
        ("APPROVED".to_owned(), Some(*delegator.as_uuid())),
        "the authority used is the scoped delegator's"
    );
}

/// The inbox checks whole-run coverage only for the runs it lists, and still for every one
/// of them: a scoped holder's decided run stays in their completed box, and a completed run
/// of another entity never appears there or opens.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scoped_holders_completed_box_keeps_its_own_runs_only(pool: PgPool) {
    let (org, maker, holder) = fixtures::setup(&pool).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), maker, None).await;
    let (inside, outside) = runs_in_two_entities(&pool, org, *maker.as_uuid()).await;
    let entity = fixtures::run_entity(&pool, inside).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), holder, Some(entity)).await;
    let ctx = fixtures::ctx(&pool, org, holder, &["EXECUTIVE"], None).await;
    let (status, decided) = fixtures::approve_in_inbox(&ctx, inside).await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    sqlx::query("UPDATE payroll_draft_runs SET status = 'APPROVED' WHERE id = $1")
        .bind(outside)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = ctx
        .call(
            "GET",
            "/api/v1/approvals?box=completed&source=payroll",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ids: Vec<&str> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec![format!("payroll_run:{inside}")], "{body}");
    expect_outside_unseen(&ctx, outside).await;
}
