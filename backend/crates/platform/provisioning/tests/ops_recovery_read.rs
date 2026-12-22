// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, dead_code)]
#[path = "fixtures/ops_recovery.rs"]
mod fixture;
use console_kernel_core::OrgId;
use console_platform_provisioning::OpsRecoveryCommand as C;
use fixture::*;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_member_notice_counts_only_the_viewers_own_account(pool: PgPool) {
    let h = Harness::new(pool, true, true).await;
    let account = console_platform_test_support::seed_active_user(
        &h.owner,
        *h.org.as_uuid(),
        "MEMBER",
        "notice-reader",
    )
    .await;
    let now = OffsetDateTime::now_utc();
    let viewer = |id| {
        console_platform_authz::Principal::new(
            id,
            h.org,
            Default::default(),
            console_kernel_core::BranchScope::All,
        )
    };
    let tenant =
        h.p.read_ops_recovery(&h.runtime, h.org, false, now)
            .await
            .unwrap();
    let own =
        h.p.read_member_recovery(&h.runtime, &viewer(account), now)
            .await
            .unwrap();
    assert!(tenant.active_accounts > 1);
    assert_eq!(own.active_accounts, 1);
    assert_eq!(own.ops_enrolled, tenant.ops_enrolled);
    let foreign =
        h.p.read_member_recovery(&h.runtime, &viewer(h.a), now)
            .await
            .unwrap();
    assert_eq!(foreign.active_accounts, 0);
    let ops =
        h.p.read_member_recovery(&h.runtime, &viewer(h.ops).with_tenant_ops(true), now)
            .await
            .unwrap();
    assert_eq!(ops.active_accounts, tenant.active_accounts);
}

/// An account manager over the whole tenant who is not its ops holder reads the tenant's count
/// through the grant, not their own account's.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tenant_wide_account_manager_counts_every_account(pool: PgPool) {
    let h = Harness::new(pool, true, true).await;
    let org = *h.org.as_uuid();
    let manager =
        console_platform_test_support::seed_active_user(&h.owner, org, "MEMBER", "accounts").await;
    let (role, maker) = (Uuid::new_v4(), *h.ops.as_uuid());
    for sql in [
        "INSERT INTO access_roles(org_id,id,name_ko,status,version,created_by) VALUES ($1,$2,'Accounts','ACTIVE',1,$4)",
        "INSERT INTO access_role_versions(org_id,role_id,version,name_ko,status,change_mode,created_by) \
           VALUES ($1,$2,1,'Accounts','ACTIVE','SETUP',$4)",
        "INSERT INTO access_role_lines(org_id,role_id,version,domain,levels) VALUES ($1,$2,1,'access','{view,edit}')",
        "INSERT INTO access_grants(org_id,account_id,role_id,scope_kind,valid_from,effective_in_setup,change_mode, \
           reason_code,granted_by) VALUES ($1,$3,$2,'TENANT',now()-interval '1 day',true,'SETUP','TEST',$4)",
    ] {
        sqlx::query(sql)
            .bind(org)
            .bind(role)
            .bind(manager.as_uuid())
            .bind(maker)
            .execute(&h.owner)
            .await
            .unwrap();
    }
    let now = OffsetDateTime::now_utc();
    let tenant =
        h.p.read_ops_recovery(&h.runtime, h.org, false, now)
            .await
            .unwrap();
    let viewer = console_platform_authz::Principal::new(
        manager,
        h.org,
        Default::default(),
        console_kernel_core::BranchScope::All,
    );
    let read =
        h.p.read_member_recovery(&h.runtime, &viewer, now)
            .await
            .unwrap();
    assert!(tenant.active_accounts > 1);
    assert_eq!(read.active_accounts, tenant.active_accounts);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn ops_recovery_events_and_actor_names_follow_each_committed_step(pool: PgPool) {
    let h = Harness::new(pool, true, true).await;
    let id = h.approved().await;
    let read =
        h.p.read_ops_recovery(&h.runtime, h.org, false, OffsetDateTime::now_utc())
            .await
            .unwrap();
    let name: Option<String> = sqlx::query_scalar("SELECT display_name FROM users WHERE id=$1")
        .bind(h.a.as_uuid())
        .fetch_one(&h.owner)
        .await
        .unwrap();
    assert_eq!(
        read.request.unwrap().requested_by_name.as_deref(),
        name.as_deref()
    );
    h.command(
        h.ops,
        h.org,
        id,
        C::Cancel {
            reason: "Retained device".into(),
        },
    )
    .await
    .unwrap();
    let read =
        h.p.read_ops_recovery(&h.runtime, h.org, false, OffsetDateTime::now_utc())
            .await
            .unwrap();
    let name: String = sqlx::query_scalar("SELECT display_name FROM users WHERE id=$1")
        .bind(h.ops.as_uuid())
        .fetch_one(&h.owner)
        .await
        .unwrap();
    assert_eq!(
        read.request.unwrap().cancelled_by_name.as_deref(),
        Some(name.as_str())
    );
    let second = h.approved().await;
    h.force_hold_elapse(second).await;
    h.vendor(h.a, second, C::Issue).await.unwrap();
    for org in [h.org, OrgId::platform()] {
        let actions: Vec<String> = sqlx::query_scalar("SELECT a.action FROM resource_changes c JOIN audit_events a ON a.id=c.audit_event_id WHERE c.org_id=$1 AND c.resource_type='ops_recovery' ORDER BY c.seq")
            .bind(org.as_uuid()).fetch_all(&h.owner).await.unwrap();
        assert_eq!(
            actions,
            vec![
                "platform.tenant.ops_recovery.open",
                "platform.tenant.ops_recovery.approve",
                "platform.tenant.ops_recovery.cancel",
                "platform.tenant.ops_recovery.open",
                "platform.tenant.ops_recovery.approve",
                "platform.tenant.ops_recovery.issue"
            ]
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn ops_recovery_evidence_identifier(pool: PgPool) {
    let h = Harness::new(pool, true, true).await;
    for text in [
        "900101-1234567",
        "９００１０１－１２３４５６７",
        "９０ ０１０１ - １２３ ４５６７",
        "901231‐1234567",
        "901231‑1234567",
        "901231‒1234567",
        "901231–1234567",
        "901231—1234567",
        "901231―1234567",
        "901231－1234567",
        "901231_1234567",
        "901231.1234567",
    ] {
        for name in [false, true] {
            let mut command = open();
            if let C::Open {
                authoriser_name,
                evidence_ref,
                ..
            } = &mut command
            {
                if name {
                    *authoriser_name = text.into();
                } else {
                    *evidence_ref = text.into();
                }
            }
            h.refusal(
                h.a,
                Uuid::new_v4(),
                command,
                "ops_recovery_evidence_identifier",
            )
            .await;
        }
    }
    assert_eq!(h.recovery_codes().await, 0);
}
