// SPDX-License-Identifier: LicenseRef-Proprietary
//! The setup phase in a settings write: the write holds the phase it read, so go-live waits until it
//! commits, and a paid payroll ends the at-once loosening even before go-live.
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
    let facts = PgSettingsTx {
        tx: &mut tx,
        org,
        write: true,
        step_up: None,
    }
    .facts()
    .await
    .unwrap();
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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_paid_payroll_ends_the_at_once_loosening_even_in_setup(pool: sqlx::PgPool) {
    let org = OrgId::new();
    let user =
        console_platform_test_support::seed_org_and_super_admin(&pool, *org.as_uuid(), "paid")
            .await;
    let mut tx = pool.begin().await.unwrap();
    // The run alone, without its pay group and lines: the loosening test reads only its status.
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO payroll_draft_runs (org_id,kind,pay_group_id,attribution_month,pay_date,period_start,period_end,\
         variable_period_start,variable_period_end,source_label,status,created_by,submitted_by,submitted_at) \
         VALUES ($1,'REGULAR',gen_random_uuid(),DATE '2026-11-01',DATE '2026-11-25',DATE '2026-11-01',DATE '2026-11-30',\
         DATE '2026-11-01',DATE '2026-11-30','paid-in-setup','PAID',$2,$2,now())",
    )
    .bind(org.as_uuid())
    .bind(user.as_uuid())
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let onboarding: bool = sqlx::query_scalar("SELECT tenant_setting_onboarding($1)")
        .bind(org.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!onboarding);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_routing_read_for_a_list_takes_no_lock_and_no_transaction_id(pool: sqlx::PgPool) {
    let org = OrgId::new();
    console_platform_test_support::seed_org_and_super_admin(&pool, *org.as_uuid(), "list").await;
    let mut tx = pool.begin().await.unwrap();
    crate::read::approval_routes_for_read_in_tx(
        tx.as_mut(),
        org,
        SettingKey::ApprovalPolicyOrgStructure,
    )
    .await
    .unwrap();
    let xid: Option<String> = sqlx::query_scalar("SELECT pg_current_xact_id_if_assigned()::text")
        .fetch_one(tx.as_mut())
        .await
        .unwrap();
    assert_eq!(xid, None);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settings_preview_reads_the_phase_without_a_lock(pool: sqlx::PgPool) {
    let org = OrgId::new();
    console_platform_test_support::seed_org_and_super_admin(&pool, *org.as_uuid(), "plan").await;
    let mut tx = pool.begin().await.unwrap();
    let facts = PgSettingsTx {
        tx: &mut tx,
        org,
        write: false,
        step_up: None,
    }
    .facts()
    .await
    .unwrap();
    assert!(facts.setup);
    let xid: Option<String> = sqlx::query_scalar("SELECT pg_current_xact_id_if_assigned()::text")
        .fetch_one(tx.as_mut())
        .await
        .unwrap();
    assert_eq!(xid, None);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settings_preview_asks_no_reason_in_setup_without_a_lock(pool: sqlx::PgPool) {
    let org = OrgId::new();
    console_platform_test_support::seed_org_and_super_admin(&pool, *org.as_uuid(), "why").await;
    let mut tx = pool.begin().await.unwrap();
    let reason = PgSettingsTx {
        tx: &mut tx,
        org,
        write: false,
        step_up: None,
    }
    .validate_reason("", None)
    .await
    .unwrap();
    assert_eq!(reason.code, SETUP_REASON);
    let xid: Option<String> = sqlx::query_scalar("SELECT pg_current_xact_id_if_assigned()::text")
        .fetch_one(tx.as_mut())
        .await
        .unwrap();
    assert_eq!(xid, None);
}
