// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use super::{statements::Statements, support::event};
use console_kernel_core::{BranchScope, OrgId};
use console_platform_access::{
    AccessService,
    log_review::{feed, record},
};
use console_platform_authz::Principal;
use console_platform_test_support::{runtime_role_pool, seed_org_and_super_admin};
use serde_json::json;
use sqlx::PgPool;
use tracing::instrument::WithSubscriber;
use tracing_subscriber::util::SubscriberInitExt;

/// From the sixth run on, a statement the connection keeps may get one plan for all values.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn no_page_and_no_review_is_planned_for_another_one(pool: PgPool) {
    let org = OrgId::new();
    let user = seed_org_and_super_admin(&pool, *org.as_uuid(), "plans").await;
    sqlx::query("UPDATE users SET is_tenant_ops=true WHERE id=$1")
        .bind(user.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    for day in 1..=8 {
        let at = format!("2026-09-{day:02}T02:00:00Z");
        event(&pool, org, user, "employee.rrn_reveal", &at, json!({})).await;
    }
    let one = runtime_role_pool(&pool).await.options().clone();
    let one = one.max_connections(1);
    let one = one
        .connect_with(pool.connect_options().as_ref().clone())
        .await
        .unwrap();
    let service = AccessService::new(one.clone(), None);
    let principal = Principal::new(user, org, Default::default(), BranchScope::All);
    tracing_subscriber::registry().try_init().ok();
    let statements = Statements::default();
    for month in 1..=7 {
        let period = format!("2026-{month:02}");
        let key = format!("plans-start-key-{month}");
        record::start(&service, principal.clone(), period, key)
            .with_subscriber(statements.dispatch())
            .await
            .unwrap();
        for search in [None, Some("employee")] {
            let query = json!({"period":"2026-09","search":search,"limit":2});
            let query = serde_json::from_value(query).unwrap();
            let page = feed::get(&service, principal.clone(), query)
                .with_subscriber(statements.dispatch())
                .await
                .unwrap();
            assert_eq!(page["items"].as_array().unwrap().len(), 2);
        }
    }
    let (log, other): (Vec<_>, Vec<_>) = statements
        .take()
        .iter()
        .map(|sql| sql.trim().to_owned())
        .partition(|sql| sql.contains("ordinary_audit_events"));
    let kept = async |sent: Vec<String>| -> Vec<String> {
        sqlx::query_scalar(
            "SELECT statement FROM pg_prepared_statements WHERE btrim(statement,E' \\n')=ANY($1)",
        )
        .bind(sent)
        .fetch_all(&one)
        .await
        .unwrap()
    };
    assert!(log.len() > 7 * 6, "capture the reads of the log");
    assert!(
        !kept(other).await.is_empty(),
        "see what the connection keeps"
    );
    assert_eq!(kept(log).await, Vec::<String>::new());
}
