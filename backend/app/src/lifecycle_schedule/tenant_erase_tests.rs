// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::should_erase;
use console_platform_test_support::governed_erase;

use console_kernel_core::OrgId;
use console_platform_provisioning::PlatformProvisioner;
use console_platform_test_support::{runtime_role_pool, seed_org_and_super_admin};
use sqlx::{PgPool, postgres::PgPoolOptions};
use uuid::Uuid;

#[test]
fn a_release_api_never_erases_and_a_single_process_build_needs_the_connection() {
    for connected in [false, true] {
        for single_process in [false, true] {
            assert!(should_erase(true, single_process, connected));
        }
        assert!(!should_erase(false, false, connected));
        assert_eq!(should_erase(false, true, connected), connected);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn idle_worker_recovers_distinct_organizations_with_the_same_ledger_sequence(owner: PgPool) {
    let force = PgPoolOptions::new()
        .max_connections(2)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET ROLE console_platform_force_cmd")
                    .execute(conn)
                    .await?;
                Ok(())
            })
        })
        .connect_with(owner.connect_options().as_ref().clone())
        .await
        .unwrap();
    let approver = seed_org_and_super_admin(&owner, *OrgId::platform().as_uuid(), "witness").await;
    let rt = runtime_role_pool(&owner).await;
    let receipt_count = || {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM tenant_erase_witness_emissions")
            .fetch_one(&owner)
    };
    let subscriber = || {
        tracing_subscriber::fmt()
            .with_writer(std::io::sink)
            .finish()
    };
    let mut organizations = Vec::new();
    for label in ["witness-a", "witness-b"] {
        let org: Uuid = sqlx::query_scalar("INSERT INTO organizations (slug, name, status) VALUES ($1, $1, 'ARCHIVED') RETURNING id")
            .bind(label).fetch_one(&owner).await.unwrap();
        governed_erase::due(&owner, org, *approver.as_uuid()).await;
        assert_eq!(
            PlatformProvisioner::run_due_tenant_erases(&force)
                .await
                .unwrap(),
            1
        );
        if organizations.is_empty() {
            let _guard = tracing::subscriber::set_default(subscriber());
            super::run_tenant_erase_tick(&rt, Some(&force), true).await;
            assert_eq!(receipt_count().await.unwrap(), 1);
        }
        organizations.push(org);
    }
    let ledger: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT org_id, seq FROM erasure_ledger WHERE org_id = ANY($1) ORDER BY org_id",
    )
    .bind(&organizations)
    .fetch_all(&owner)
    .await
    .unwrap();
    organizations.sort();
    assert_eq!(ledger, [(organizations[0], 1), (organizations[1], 1)]);
    assert_eq!(
        PlatformProvisioner::run_due_tenant_erases(&force)
            .await
            .unwrap(),
        0
    );

    {
        let _off = tracing::subscriber::set_default(tracing::subscriber::NoSubscriber::default());
        super::run_tenant_erase_tick(&rt, Some(&force), true).await;
        assert_eq!(receipt_count().await.unwrap(), 1);
    }
    // A restarted worker can emit pending receipts without force credentials.
    let _guard = tracing::subscriber::set_default(subscriber());
    let restarted = runtime_role_pool(&owner).await;
    super::run_tenant_erase_tick(&restarted, None, true).await;
    assert_eq!(receipt_count().await.unwrap(), 2);
    assert_eq!(
        PlatformProvisioner::emit_pending_erase_witnesses(&restarted)
            .await
            .unwrap(),
        0
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_erasure_that_does_not_happen_raises_the_overdue_gauge(owner: PgPool) {
    let approver = seed_org_and_super_admin(&owner, *OrgId::platform().as_uuid(), "overdue").await;
    let rt = runtime_role_pool(&owner).await;
    let org: Uuid = sqlx::query_scalar("INSERT INTO organizations (slug, name, status) VALUES ('overdue', 'Overdue', 'ARCHIVED') RETURNING id")
        .fetch_one(&owner).await.unwrap();
    let recorder = metrics_exporter_prometheus::PrometheusBuilder::new().build_recorder();
    let _local = metrics::set_default_local_recorder(&recorder);
    let gauge = "console_platform_tenant_erase_overdue";
    super::run_tenant_erase_tick(&rt, None, true).await;
    assert!(recorder.handle().render().contains(&format!("{gauge} 0")));
    // Due since yesterday, and no worker that could run it.
    governed_erase::due(&owner, org, *approver.as_uuid()).await;
    super::run_tenant_erase_tick(&rt, None, true).await;
    assert!(recorder.handle().render().contains(&format!("{gauge} 1")));
}
