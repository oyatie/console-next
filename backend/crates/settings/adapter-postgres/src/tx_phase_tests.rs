// SPDX-License-Identifier: LicenseRef-Proprietary
//! A write that read the setup phase holds it: go-live waits until that write commits, so a
//! loosening or an unrouted change never takes the setup path after the tenant went live.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use super::*;
use console_settings_domain::SettingKey;

async fn go_live_waits(pool: &sqlx::PgPool, org: OrgId) -> bool {
    let mut other = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL lock_timeout = '200ms'")
        .execute(other.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE tenant_phase SET phase = 'OPERATING' WHERE org_id = $1")
        .bind(org.as_uuid())
        .execute(other.as_mut())
        .await
        .is_err()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settings_write_holds_the_setup_phase_it_read(pool: sqlx::PgPool) {
    let org = OrgId::new();
    console_platform_test_support::seed_org_and_super_admin(&pool, *org.as_uuid(), "phase").await;
    let mut tx = pool.begin().await.unwrap();
    let facts = PgSettingsTx { tx: &mut tx, org }.facts().await.unwrap();
    assert!(facts.setup);
    assert!(go_live_waits(&pool, org).await);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_routing_read_holds_the_setup_phase_it_read(pool: sqlx::PgPool) {
    let org = OrgId::new();
    console_platform_test_support::seed_org_and_super_admin(&pool, *org.as_uuid(), "route").await;
    let mut tx = pool.begin().await.unwrap();
    let routed = crate::read::approval_routes_in_tx(
        tx.as_mut(),
        org,
        SettingKey::ApprovalPolicyOrgStructure,
    )
    .await
    .unwrap();
    assert!(!routed);
    assert!(go_live_waits(&pool, org).await);
}
