// SPDX-License-Identifier: LicenseRef-Proprietary
//! The inbox of somebody who manages access while many closings are open.
use console_kernel_core::{OrgId, UserId};
use console_orgchange_adapter_postgres::{PgOrgChangeError, open_access_moves_in_tx};
use sqlx::PgPool;
use time::OffsetDateTime;
use tracing::instrument::WithSubscriber;
use uuid::Uuid;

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

/// What waits for `reader`, and how many statements reading it takes.
async fn waiting(t: &Tenant, reader: UserId) -> (Vec<usize>, usize) {
    let logs = Logs::default();
    let writer = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .json()
        .with_max_level(tracing::Level::DEBUG)
        .with_writer(move || writer.clone())
        .finish();
    let rt = console_platform_test_support::runtime_role_pool(&t.owner).await;
    let (org, now) = (OrgId::from_uuid(t.org), OffsetDateTime::now_utc());
    let read = console_platform_db::with_org_conn::<_, _, PgOrgChangeError>(&rt, org, move |tx| {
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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn more_closings_and_more_access_take_no_more_reads(pool: PgPool) {
    let t = tenant(pool).await;
    let reader = user(&t.owner, t.org, "MEMBER").await;
    for domain in ["access", "hr_basic"] {
        grant_levels(&t.owner, reader, domain, &["view", "edit"]).await;
    }
    many(&t, 1, 1).await;
    // The first log of a process can miss statements: another test's thread may register them unlogged.
    waiting(&t, reader).await;
    let (one, reads) = waiting(&t, reader).await;
    assert_eq!(one, [1]);
    assert_ne!(reads, 0);
    many(&t, 5, 4).await;
    let (all, again) = waiting(&t, reader).await;
    assert_eq!(all.iter().sum::<usize>(), 21);
    assert_eq!(again, reads);
}
