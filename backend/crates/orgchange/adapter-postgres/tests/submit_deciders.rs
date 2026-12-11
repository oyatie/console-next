// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! PG18 integration tests for submit refusing an approval step nobody can decide, naming
//! it, with a solo administrator deciding alone through the sole-holder fallback as the
//! one way past.
#[path = "step_authority/support.rs"]
mod support;

use console_orgchange_adapter_postgres::PgOrgChangeError;
use console_orgchange_domain::OrgChangeStatus;
use console_platform_request_context::scope_org;
use serde_json::json;
use sqlx::PgPool;
use support::*;

/// The seeded administrator leaves, so only the accounts a test adds can decide.
async fn without_admin(w: &World) {
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(*w.admin.as_uuid())
        .execute(&w.pool)
        .await
        .unwrap();
}

fn message(result: Result<impl std::fmt::Debug, PgOrgChangeError>) -> String {
    match result {
        Err(PgOrgChangeError::Domain(e)) => e.message,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_grant_nobody_holds_refuses_submit_naming_the_step(pool: PgPool) {
    let w = world(&pool, "grant-nobody-holds", RELEASED).await;
    without_admin(&w).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let (approver, _) = person(&w, "approver", APPROVES).await;
    policy(&w, &[("GRANT_HOLDER", Some("pay::approve"), None)]).await;
    let id = draft(&w, drafter, None).await;
    let before = snapshot(&pool, id).await;
    let refused = scope_org(w.org, w.store.submit(drafter, id)).await;
    assert!(message(refused).contains("step 1 (pay::approve)"));
    let refused = scope_org(w.org, w.store.submit(drafter, id)).await;
    assert_eq!(code(refused), Some("approval_step_undecidable"));
    assert_eq!(
        snapshot(&pool, id).await,
        before,
        "a refused submit writes nothing"
    );

    support::org_change_fixtures::grant_levels(&pool, approver, "pay", &["view", "approve"]).await;
    let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
    assert_eq!(submitted.summary.status, OrgChangeStatus::InApproval);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_solo_administrator_submits_to_decide_alone_unless_the_tenant_refuses_it(pool: PgPool) {
    let w = world(&pool, "solo-admin", RELEASED).await;
    without_admin(&w).await;
    let both = &[("org", &["view", "edit", "approve"][..])];
    let (solo, _) = person(&w, "solo", both).await;
    // The built-in chain: every step falls to an approver, and only the drafter is one.
    let alone = draft(&w, solo, None).await;
    let submitted = scope_org(w.org, w.store.submit(solo, alone)).await.unwrap();
    assert_eq!(submitted.summary.status, OrgChangeStatus::InApproval);

    setting(
        &pool,
        w.org,
        w.admin,
        "authz.sole_holder.mode",
        json!("refuse"),
    )
    .await;
    let refused = draft(&w, solo, None).await;
    let before = snapshot(&pool, refused).await;
    let result = scope_org(w.org, w.store.submit(solo, refused)).await;
    assert_eq!(code(result), Some("approval_step_undecidable"));
    assert_eq!(snapshot(&pool, refused).await, before);
}
