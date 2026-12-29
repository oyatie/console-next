// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_platform_test_support::governed_erase;

use console_app::{AppConfig, AppState, install_metrics_recorder, serve};
use console_kernel_core::OrgId;
use console_platform_audit_chain::{
    ChainReportKind, InMemoryEd25519Signer, SealConfig, SealSigner, seal_org_once, verify_org_chain,
};
use console_platform_test_support::seed_org_and_super_admin;
use sqlx::{ConnectOptions, PgPool, postgres::PgPoolOptions};
use std::{sync::Arc, time::Duration};

#[path = "support/apalis.rs"]
mod apalis;

fn serving_url(owner: &PgPool, role: &str, password_env: &str) -> String {
    owner
        .connect_options()
        .as_ref()
        .clone()
        .username(role)
        .password(&std::env::var(password_env).expect("disposable role password is required"))
        .to_url_lossy()
        .to_string()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn worker_from_config_runs_a_due_tenant_erase(owner: PgPool) {
    apalis::provision(&owner).await;

    let target = OrgId::new();
    let admin = seed_org_and_super_admin(&owner, *target.as_uuid(), "Erase target").await;
    let approver = seed_org_and_super_admin(&owner, *OrgId::platform().as_uuid(), "Approver").await;
    sqlx::query("UPDATE organizations SET status='ARCHIVED' WHERE id=$1")
        .bind(target.as_uuid())
        .execute(&owner)
        .await
        .unwrap();
    governed_erase::due(&owner, *target.as_uuid(), *approver.as_uuid()).await;
    // The worker keeps clear of the nightly release; this test may run at any hour.
    sqlx::query("CREATE OR REPLACE FUNCTION platform_erasure_start(p_at TIMESTAMPTZ) RETURNS TIMESTAMPTZ LANGUAGE sql IMMUTABLE AS 'SELECT p_at'")
        .execute(&owner)
        .await
        .unwrap();

    let config = AppConfig::from_pairs([
        ("CONSOLE_APP_ROLE", "worker".to_owned()),
        ("CONSOLE_HTTP_ADDR", "127.0.0.1:0".to_owned()),
        (
            "DATABASE_URL",
            serving_url(&owner, "console_rt", "CONSOLE_TEST_RUNTIME_PASSWORD"),
        ),
        (
            "PLATFORM_FORCE_COMMAND_DATABASE_URL",
            serving_url(
                &owner,
                "console_platform_force_cmd",
                "CONSOLE_TEST_FORCE_PASSWORD",
            ),
        ),
    ])
    .unwrap();
    // As on a busy server: the day's step still holds the company when the erasure has claimed it.
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "CREATE FUNCTION take_a_while() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN PERFORM pg_sleep(TG_ARGV[0]::float8); RETURN NEW; END';
         CREATE TRIGGER zz_slow AFTER INSERT ON lifecycle_case_clock_runs FOR EACH ROW
             WHEN (NEW.org_id = '{}') EXECUTE FUNCTION take_a_while(1);
         CREATE TRIGGER zz_slow BEFORE UPDATE OF attempted_at ON tenant_erase_requests FOR EACH ROW EXECUTE FUNCTION take_a_while(0.5)",
        target.as_uuid()
    )))
    .execute(&owner)
    .await
    .unwrap();
    let state = AppState::from_config(config.clone()).await.unwrap();
    let metrics = install_metrics_recorder().unwrap();
    // The first production interval tick is immediate; no test-only scheduler path.
    // Ten seconds, and the one and a half slept above.
    let erased = tokio::time::timeout(Duration::from_millis(11_500), async {
        loop {
            let erased: bool = sqlx::query_scalar(
                "SELECT erased_at IS NOT NULL FROM tenant_erase_requests WHERE target_org_id=$1",
            )
            .bind(target.as_uuid())
            .fetch_one(&owner)
            .await
            .unwrap();
            if erased {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    });
    tokio::select! {
        result = serve(config, state.clone()) => panic!("worker stopped before erasing the due tenant: {result:?}"),
        result = erased => if result.is_err() {
            let (tried, failure): (bool, Option<String>) = sqlx::query_as(
                "SELECT attempted_at IS NOT NULL, failure FROM tenant_erase_requests WHERE target_org_id=$1",
            )
            .bind(target.as_uuid())
            .fetch_one(&owner)
            .await
            .unwrap();
            panic!("the real worker must execute the due tenant erase: tried {tried}, failure {failure:?}");
        }
    }
    state.shutdown_realtime().await;

    let remaining: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM organizations WHERE id=$1) + (SELECT count(*) FROM users WHERE id=$2)",
    )
    .bind(target.as_uuid())
    .bind(admin.as_uuid())
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(remaining, 0, "the tenant and its account must be erased");
    let receipts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM audit_events WHERE action='platform.tenant.erase.run'),
                (SELECT count(*) FROM resource_changes WHERE resource_type='tenant_erase')",
    )
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(
        receipts,
        (1, 1),
        "erase publishes its audit and live receipt"
    );
    assert!(
        metrics
            .render()
            .contains("console_platform_tenant_erase_total{action=\"run\"} 1")
    );
}

/// What our operators did in the erased company joins the platform's sealed record; the company's
/// own older rows do not, because a row before the end of the chain reads as tampering.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_erasure_keeps_the_platform_chain_whole_and_our_operators_acts_in_it(owner: PgPool) {
    let (platform, target) = (OrgId::platform(), OrgId::new());
    seed_org_and_super_admin(&owner, *target.as_uuid(), "Erase target").await;
    let operator = seed_org_and_super_admin(&owner, *platform.as_uuid(), "Operator").await;
    sqlx::query("UPDATE organizations SET status='ARCHIVED' WHERE id=$1")
        .bind(target.as_uuid())
        .execute(&owner)
        .await
        .unwrap();
    for (org, action) in [
        (platform, "platform.before"),
        (target, "support.access"),
        (platform, "platform.after"),
    ] {
        sqlx::query("INSERT INTO audit_events(org_id,actor,action,target_type,target_id,trace_id,span_id,occurred_at,after_snap)
                     VALUES($1,$2,$3,'support_sessions','visit',repeat('a',32),repeat('b',16),now(),'{\"path\":\"/api/v1/org\"}')")
            .bind(org.as_uuid())
            .bind(operator.as_uuid())
            .bind(action)
            .execute(&owner)
            .await
            .unwrap();
    }
    let rt = PgPoolOptions::new()
        .connect(&serving_url(
            &owner,
            "console_rt",
            "CONSOLE_TEST_RUNTIME_PASSWORD",
        ))
        .await
        .unwrap();
    let signer: Arc<dyn SealSigner> = Arc::new(InMemoryEd25519Signer::generate().unwrap());
    let config = SealConfig::default();
    let later = time::OffsetDateTime::now_utc() + time::Duration::minutes(5);
    let sealed = seal_org_once(&rt, platform, &signer, later, &config)
        .await
        .unwrap();
    assert!(sealed.is_some());

    governed_erase::due(&owner, *target.as_uuid(), *operator.as_uuid()).await;
    let force = PgPoolOptions::new()
        .connect(&serving_url(
            &owner,
            "console_platform_force_cmd",
            "CONSOLE_TEST_FORCE_PASSWORD",
        ))
        .await
        .unwrap();
    let erased: i64 =
        sqlx::query_scalar("SELECT platform_run_tenant_erase(platform_claim_due_tenant_erase())")
            .fetch_one(&force)
            .await
            .unwrap();
    assert_eq!(erased, 1);

    let resealed = seal_org_once(&rt, platform, &signer, later, &config)
        .await
        .unwrap();
    assert!(resealed.is_some());
    let report = verify_org_chain(&rt, platform, &signer, later, &config)
        .await
        .unwrap();
    assert_eq!(report.kind, ChainReportKind::Ok);
    assert!(!report.unsealed_tail);
    let kept: (uuid::Uuid, String) = sqlx::query_as(
        "SELECT actor, after_snap->>'path' FROM audit_events WHERE org_id=$1 AND action='platform.tenant.operator_act' AND target_id=$2::text",
    )
    .bind(platform.as_uuid())
    .bind(target.as_uuid())
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(kept, (*operator.as_uuid(), "/api/v1/org".to_owned()));
}
