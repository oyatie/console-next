// SPDX-License-Identifier: LicenseRef-Proprietary
//! The inbox of somebody who manages access while many closings are open.
use console_kernel_core::{OrgId, UserId};
use console_orgchange_adapter_postgres::{PgOrgChangeError, open_access_moves_in_tx};
use console_platform_test_support::runtime_role_pool;
use http::StatusCode;
use sqlx::PgPool;
use time::OffsetDateTime;
use tracing::instrument::WithSubscriber;
use uuid::Uuid;

use super::access_moves::Manager;
use super::fixture::{Tenant, seed, tenant};
use super::harness::user;
use super::org_change_fixtures::grant_levels;
use super::reference_logs::Logs;

/// `closings` approved closings, each of a department with `rows` people's access on it.
async fn many(t: &Tenant, closings: usize, rows: usize) {
    let role = user(&t.owner, t.org, "MEMBER").await;
    grant_levels(&t.owner, role, "hr_basic", &["view"]).await;
    let (org, actor, role) = (t.org, t.actor, *role.as_uuid());
    for _ in 0..closings {
        let team = t.dept("Team", t.sites[0]).await;
        let change = Uuid::new_v4();
        let number = change.as_u128() % 1_000_000_000;
        sqlx::query(
            "INSERT INTO users (id, org_id, display_name, roles) \
             SELECT gen_random_uuid(), $1, $2, '{MEMBER}' FROM generate_series(1, $3::int)",
        )
        .bind(org)
        .bind(change.to_string())
        .bind(i32::try_from(rows).unwrap())
        .execute(&t.owner)
        .await
        .unwrap();
        seed(&t.owner, org, format!(
            "INSERT INTO org_change_requests (id, org_id, code, kind, status, target_kind, target_ref, target_label, \
               effective_date, reason, proposal, drafted_by, idempotency_key, request_fingerprint) \
             VALUES ('{change}', '{org}', 'OC-2026-{number:09}', 'DISSOLVE', 'APPROVED', 'ORG_UNIT', '{team}', 'Team', \
               current_date + 30, 'Reorganization', '[{{\"op\": \"DISSOLVE_ORG_UNIT\", \"orgUnitId\": \"{team}\"}}]', \
               '{actor}', '{change}', repeat('a', 64)); \
             INSERT INTO access_grants (org_id, account_id, role_id, scope_kind, org_unit_id, valid_from, \
               effective_in_setup, change_mode, reason_code, granted_by) \
             SELECT '{org}', p.id, g.role_id, 'DEPARTMENT', '{team}', now() - interval '1 day', true, 'SETUP', \
               'TEST', '{actor}' FROM users p, access_grants g WHERE p.display_name = '{change}' AND g.account_id = '{role}';"
        )).await;
    }
}

/// What waits for `reader`, and how many statements reading it from `rt` takes.
async fn waiting(rt: &PgPool, org: Uuid, reader: UserId) -> (Vec<usize>, usize) {
    let logs = Logs::default();
    let writer = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .json()
        .with_max_level(tracing::Level::DEBUG)
        .with_writer(move || writer.clone())
        .finish();
    let (org, now) = (OrgId::from_uuid(org), OffsetDateTime::now_utc());
    let read = console_platform_db::with_org_conn::<_, _, PgOrgChangeError>(rt, org, move |tx| {
        Box::pin(open_access_moves_in_tx(tx, org, reader, now))
    });
    let open = read.with_subscriber(subscriber).await.unwrap();
    let raw = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
    let statements = raw
        .lines()
        .filter(|l| l.contains("\"sqlx::query\""))
        .count();
    (open.iter().map(|c| c.count).collect(), statements)
}

/// Somebody who manages access for the whole company.
async fn manager(t: &Tenant) -> UserId {
    let id = user(&t.owner, t.org, "MEMBER").await;
    for domain in ["access", "hr_basic"] {
        grant_levels(&t.owner, id, domain, &["view", "edit"]).await;
    }
    id
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn more_closings_and_more_access_take_no_more_reads(pool: PgPool) {
    let t = tenant(pool).await;
    let rt = runtime_role_pool(&t.owner).await;
    let reader = manager(&t).await;
    many(&t, 1, 1).await;
    // The first log of a process can miss statements: another test's thread may register them unlogged.
    waiting(&rt, t.org, reader).await;
    let (one, reads) = waiting(&rt, t.org, reader).await;
    assert_eq!(one, [1]);
    assert_ne!(reads, 0);
    many(&t, 5, 4).await;
    let (all, again) = waiting(&rt, t.org, reader).await;
    assert_eq!(all.iter().sum::<usize>(), 21);
    assert_eq!(again, reads);
}

/// While a release is replaced, the one before still serves from a table that has the new column already.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_column_added_while_it_serves_does_not_stop_the_read(pool: PgPool) {
    let t = tenant(pool).await;
    let rt = runtime_role_pool(&t.owner).await;
    let reader = manager(&t).await;
    many(&t, 1, 1).await;
    let (before, _) = waiting(&rt, t.org, reader).await;
    assert_eq!(before, [1]);
    sqlx::query("ALTER TABLE org_change_requests ADD COLUMN later text")
        .execute(&t.owner)
        .await
        .unwrap();
    assert_eq!(waiting(&rt, t.org, reader).await.0, before);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_that_cannot_be_read_is_said_to_be_missing(pool: PgPool) {
    let t = tenant(pool).await;
    let manager = Manager::drafter(&t).await;
    many(&t, 2, 1).await;
    assert_eq!(manager.waiting().await.len(), 2);
    // As a later release may write it, read by the one before.
    let later = "UPDATE org_change_requests SET proposal = proposal || '[{\"op\": \"LATER_OP\"}]' \
                  WHERE id = (SELECT id FROM org_change_requests ORDER BY id LIMIT 1)";
    seed(&t.owner, t.org, later.to_owned()).await;
    let inbox = "/api/v1/me/action-inbox?filter=turn";
    let (status, page) = manager.caller.send("GET", inbox, None, false).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["unavailable"][0]["source"], "access_moves", "{page}");
    assert_eq!(page["unavailable"].as_array().unwrap().len(), 1, "{page}");
    assert_eq!(page["total_is_exact"], false, "{page}");
}
