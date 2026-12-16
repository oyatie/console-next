// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use console_kernel_core::{BranchId, TenantPhase};
use console_platform_authz::access::AccessSubject;
use console_platform_db::watch_pool_timeouts;
use console_platform_test_support::{
    runtime_role_pool, seed_active_user, seed_org_and_super_admin,
};
use sqlx::postgres::PgPoolOptions;

/// A role-less member whose only branch is a `user_branches` row.
async fn member_with_a_branch(owner: &PgPool) -> (OrgId, UserId, BranchId) {
    let org = OrgId::new();
    seed_org_and_super_admin(owner, *org.as_uuid(), "principal-pool").await;
    let member = seed_active_user(owner, *org.as_uuid(), "MEMBER", "member").await;
    let region: Uuid =
        sqlx::query_scalar("INSERT INTO regions (org_id,name) VALUES ($1,'region') RETURNING id")
            .bind(org.as_uuid())
            .fetch_one(owner)
            .await
            .unwrap(); // rls-arming: ok owner fixture
    let branch: Uuid = sqlx::query_scalar(
        "INSERT INTO branches (org_id,region_id,name) VALUES ($1,$2,'branch') RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(region)
    .fetch_one(owner)
    .await
    .unwrap(); // rls-arming: ok owner fixture
    sqlx::query("INSERT INTO user_branches (org_id,user_id,branch_id) VALUES ($1,$2,$3)")
        .bind(org.as_uuid())
        .bind(member.as_uuid())
        .bind(branch)
        .execute(owner)
        .await
        .unwrap(); // rls-arming: ok owner fixture
    (org, member, BranchId::from_uuid(branch))
}

/// A runtime-role pool with one connection that waits 200 ms for it. The connection opens in the
/// background, outside that bound, since a busy machine can take longer to connect; once it is
/// idle a caller takes it without a round trip, so only the starved reads meet the 200 ms.
async fn one_connection_pool(owner: &PgPool) -> PgPool {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        // Without an idle reaper the pool opens its minimum at once, outside the acquire timeout.
        .min_connections(1)
        .idle_timeout(None)
        .max_lifetime(None)
        .test_before_acquire(false)
        .acquire_timeout(std::time::Duration::from_millis(200))
        .after_connect(|conn, _meta| {
            Box::pin(async move {
                sqlx::query("SET ROLE console_rt").execute(conn).await?;
                Ok(())
            })
        })
        .connect_lazy_with(owner.connect_options().as_ref().clone());
    tokio::time::timeout(std::time::Duration::from_secs(60), async {
        while pool.num_idle() == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the pool opened its connection");
    pool
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_member_principal_keeps_its_live_branch(owner: PgPool) {
    let (org, member, branch) = member_with_a_branch(&owner).await;
    let rt = runtime_role_pool(&owner).await;
    let principal = tenant_principal(
        &rt,
        member,
        org,
        BTreeSet::new(),
        AccessScope::legacy_org(org),
        SubjectFreshness::default(),
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        principal.branch_scope,
        console_kernel_core::BranchScope::Branches(BTreeSet::from([branch]))
    );
}

/// The app answers 503 + Retry-After for a request whose database helper timed out
/// on the pool; the request boundary's reads must mark it, not end as an opaque 500.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_pool_timeout_at_the_request_boundary_is_marked_for_a_retry(owner: PgPool) {
    let (org, member, _) = member_with_a_branch(&owner).await;
    let starved = one_connection_pool(&owner).await;
    let held = starved.acquire().await.unwrap();
    let (principal, timed_out) = watch_pool_timeouts(tenant_principal(
        &starved,
        member,
        org,
        BTreeSet::new(),
        AccessScope::legacy_org(org),
        SubjectFreshness::default(),
        None,
    ))
    .await;
    assert!(principal.is_err());
    assert!(timed_out, "the principal's pool timeout was not marked");
    let (grants, timed_out) = watch_pool_timeouts(effective_feature_grants(
        &starved,
        org,
        member,
        &console_kernel_core::BranchScope::All,
    ))
    .await;
    assert!(grants.is_err());
    assert!(timed_out, "the grants read's pool timeout was not marked");
    let (consent, timed_out) = watch_pool_timeouts(crate::privacy::family_accepted(
        &starved,
        org,
        Uuid::new_v4(),
    ))
    .await;
    assert!(consent.is_err());
    assert!(timed_out, "the consent read's pool timeout was not marked");
    drop(held);
}

#[tokio::test]
async fn access_snapshot_is_read_only_identity_bound_and_request_local() {
    let org = OrgId::new();
    let actor = Uuid::new_v4();
    for method in ["GET", "HEAD", "POST", "PATCH", "DELETE"] {
        with_request_line(
            RequestLine {
                method: method.into(),
                path: "/".into(),
            },
            async {
                let snapshot = Arc::new(AccessSnapshot::new(AccessSubject {
                    org,
                    account: actor,
                    is_ops: false,
                    phase: TenantPhase::Setup,
                    grants: Vec::new(),
                }));
                assert!(ACCESS_SNAPSHOT.with(|slot| slot.set(snapshot)).is_ok());
                assert_eq!(
                    current_access_snapshot(org, actor).is_some(),
                    matches!(method, "GET" | "HEAD")
                );
                assert!(current_access_snapshot(OrgId::new(), actor).is_none());
                assert!(current_access_snapshot(org, Uuid::new_v4()).is_none());
            },
        )
        .await;
    }
    with_request_line(
        RequestLine {
            method: "GET".into(),
            path: "/".into(),
        },
        async {
            assert!(current_access_snapshot(org, actor).is_none());
        },
    )
    .await;
    assert!(current_access_snapshot(org, actor).is_none());
}
