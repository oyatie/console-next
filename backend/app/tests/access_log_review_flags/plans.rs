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

async fn one_connection(pool: &PgPool, tag: &str) -> (PgPool, AccessService, Principal) {
    let org = OrgId::new();
    let user = seed_org_and_super_admin(pool, *org.as_uuid(), tag).await;
    sqlx::query("UPDATE users SET is_tenant_ops=true WHERE id=$1")
        .bind(user.as_uuid())
        .execute(pool)
        .await
        .unwrap();
    let one = runtime_role_pool(pool).await.options().clone();
    let one = one.max_connections(1);
    let one = one
        .connect_with(pool.connect_options().as_ref().clone())
        .await
        .unwrap();
    let service = AccessService::new(one.clone(), None);
    let principal = Principal::new(user, org, Default::default(), BranchScope::All);
    (one, service, principal)
}

/// From the sixth run on, a statement the connection keeps may get one plan for all values.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn no_page_and_no_review_is_planned_for_another_one(pool: PgPool) {
    let (one, service, principal) = one_connection(&pool, "plans").await;
    let (org, user) = (principal.org_id, principal.user_id);
    for day in 1..=8 {
        let at = format!("2026-09-{day:02}T02:00:00Z");
        event(&pool, org, user, "employee.rrn_reveal", &at, json!({})).await;
    }
    tracing_subscriber::registry().try_init().ok();
    let statements = Statements::default();
    for month in 1..=7 {
        let period = format!("2026-{month:02}");
        let key = format!("plans-start-key-{month}");
        record::start(&service, principal.clone(), period, key)
            .with_subscriber(statements.dispatch())
            .await
            .unwrap();
        for (search, rows_only) in [(None, false), (Some("employee"), false), (None, true)] {
            let query = json!({"period":"2026-09","search":search,"rows_only":rows_only,"limit":2});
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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn no_page_reads_the_months_beside_its_own(pool: PgPool) {
    let (one, service, principal) = one_connection(&pool, "year").await;
    let org = principal.org_id.as_uuid();
    sqlx::query("INSERT INTO users(org_id,id,display_name,roles) SELECT $1,gen_random_uuid(),'Account '||n,'{}' FROM generate_series(1,2000) n")
        .bind(org).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO audit_events(org_id,actor,action,target_type,target_id,trace_id,span_id,occurred_at,created_at,after_snap,ip) SELECT $1,u.id,'employee.read','employee','test',repeat('a',32),repeat('b',16),m,m,'{\"self_read\":false,\"subject_count\":1}'::jsonb,'203.0.113.9' FROM users u CROSS JOIN generate_series('2026-01-10'::timestamptz,'2026-12-10'::timestamptz,interval '1 month') m WHERE u.org_id=$1")
        .bind(org).execute(&pool).await.unwrap();
    sqlx::raw_sql("ANALYZE audit_events; ANALYZE users; ANALYZE person_revisions")
        .execute(&pool)
        .await
        .unwrap();
    // Whole-table reads so far, of the log and of the accounts, and the rows of the log read by index.
    let scans = async || -> (i64, i64, i64) {
        sqlx::query("SELECT pg_stat_force_next_flush()")
            .execute(&one)
            .await
            .unwrap();
        sqlx::query_as("SELECT sum(seq_scan) FILTER(WHERE relname='audit_events')::bigint,sum(seq_scan) FILTER(WHERE relname='users')::bigint,sum(idx_tup_fetch) FILTER(WHERE relname='audit_events')::bigint FROM pg_stat_user_tables")
            .fetch_one(&one).await.unwrap()
    };
    for search in [
        None,
        Some("account 7"),
        Some("203.0.113"),
        Some("no-match"),
        Some("employee.read"),
        Some("%"),
    ] {
        for (rows_only, flagged) in [(false, false), (true, false), (true, true)] {
            let before = scans().await;
            let query = json!({"period":"2026-09","search":search,"rows_only":rows_only,"flagged":flagged,"limit":200});
            let query = serde_json::from_value(query).unwrap();
            feed::get(&service, principal.clone(), query).await.unwrap();
            let after = scans().await;
            assert_eq!(after.0, before.0, "{search:?} {rows_only} {flagged}");
            // A page goes through its month of 2,000 events up to three times; the year has 24,000.
            let rows = after.2 - before.2;
            assert!((1..12_000).contains(&rows), "{search:?} {rows} rows");
            // The choices of the first page name every account that acted.
            assert!(after.1 == before.1 || !rows_only, "{search:?} {flagged}");
        }
    }
}
