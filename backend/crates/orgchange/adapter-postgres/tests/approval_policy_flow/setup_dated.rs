// SPDX-License-Identifier: LicenseRef-Proprietary
//! Setup routes nothing that applies at once, but a change dated after go-live keeps the route
//! configured for it: nothing waits as approved to land unseen after go-live.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_submitted_in_setup_but_dated_later_waits_for_its_configured_approver(
    pool: PgPool,
) {
    let org = OrgId::new();
    let admin = seed_org_and_super_admin(&pool, *org.as_uuid(), "setup-dated").await;
    let drafter = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "drafter").await;
    let checker = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "checker").await;
    for user in [admin, drafter, checker] {
        person_fixtures::bind_user_to_distinct_person(&pool, user).await;
    }
    org_change_fixtures::grant_org_levels(&pool, drafter, &["view", "edit"]).await;
    org_change_fixtures::grant_org_approve(&pool, checker).await;
    enable_org_routing(&pool, org, admin).await;
    seed_policy(
        &pool,
        org,
        admin,
        1,
        &[("GRANT_HOLDER", Some("org::approve"), None, true, "ANY")],
    )
    .await;
    let phase: String = sqlx::query_scalar("SELECT phase FROM tenant_phase WHERE org_id = $1")
        .bind(*org.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(phase, "SETUP");
    let region: Uuid = sqlx::query_scalar(
        "INSERT INTO regions (org_id, name) VALUES ($1, 'Region S') RETURNING id",
    )
    .bind(*org.as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    // Dated a week out (the fixture's date): it would apply after go-live, so it routes.
    let later = insert_draft(&pool, org, drafter, "REGION", &region.to_string()).await;
    let store = released(&pool).await;
    let submitted = scope_org(org, store.submit(drafter, later)).await.unwrap();
    assert_eq!(submitted.summary.status, OrgChangeStatus::InApproval);
    assert_eq!(submitted.approval_steps.len(), 1);
}
