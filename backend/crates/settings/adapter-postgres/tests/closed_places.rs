// SPDX-License-Identifier: LicenseRef-Proprietary
//! Places that are none for a setting: closed since, or a workplace's own unit.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod settings_support;
use console_platform_db::with_org_conn;
use console_settings_adapter_postgres::{
    PgSettingsError, PgSettingsStore, planned_loosenings_in_tx,
};
use console_settings_application::Actor;
use serde_json::json;
use settings_support::*;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

/// How many planned loosenings a colleague is asked about.
async fn asked(store: &PgSettingsStore, actor: Actor) -> usize {
    with_org_conn::<_, _, PgSettingsError>(store.pool(), actor.org, move |tx| {
        Box::pin(async move {
            Ok(
                planned_loosenings_in_tx(tx.as_mut(), actor.org, Uuid::new_v4())
                    .await?
                    .len(),
            )
        })
    })
    .await
    .unwrap()
}

/// A unit at `at`: the one that stands for the workplace, or a department of it.
async fn unit(pool: &PgPool, actor: Actor, at: (Uuid, Uuid), stands_for_it: bool) -> Uuid {
    let id = Uuid::new_v4();
    // rls-arming: ok test fixture seeds as owner during setup
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO org_units (org_id, id) VALUES ('{org}', '{id}'); \
         INSERT INTO org_unit_revisions (org_id, org_unit_id, version, command_id, actor_id, payload_digest, attributes, receipt) \
         VALUES ('{org}', '{id}', 1, gen_random_uuid(), '{user}', decode(repeat('aa', 32), 'hex'), \
                 '{{\"name\": \"Assembly\", \"status\": \"active\"}}', '{{}}'); \
         INSERT INTO org_unit_placements (org_id, org_unit_id, legal_entity_id, workplace_id, represents_workplace, valid_from, change_mode, command_id) \
         VALUES ('{org}', '{id}', '{}', '{}', {stands_for_it}, DATE '2026-01-01', 'MIGRATION', gen_random_uuid());",
        at.0,
        at.1,
        org = actor.org.as_uuid(),
        user = actor.user.as_uuid(),
    )))
    .execute(pool)
    .await
    .unwrap();
    id
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_loosening_planned_for_a_place_that_closed_since_asks_nobody(pool: PgPool) {
    let (actor, store) = tenant(&pool).await;
    let (_, workplace) = scopes(&pool, actor).await;
    // While a company is being set up nothing is planned: every change holds at once.
    go_live(&pool, actor).await;
    let mut cmd = change(
        json!(60),
        Some(OffsetDateTime::now_utc() + time::Duration::days(3)),
    );
    cmd.scope_entity_id = Some(workplace);
    store
        .change_setting(actor, cmd, None, audit(), |_| Ok(()))
        .await
        .unwrap();
    assert_eq!(asked(&store, actor).await, 1);
    // rls-arming: ok test fixture closes the place as owner
    sqlx::query("UPDATE workplaces SET closed_on = CURRENT_DATE WHERE id = $1")
        .bind(workplace)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(asked(&store, actor).await, 0);
}

/// The unit that stands for a workplace is listed beside it under the same name. What is set there is read by
/// nobody, so it is refused; every other place takes a setting of its own.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplaces_own_unit_takes_no_setting(pool: PgPool) {
    let (actor, store) = tenant(&pool).await;
    let at = scopes(&pool, actor).await;
    let own = unit(&pool, actor, at, true).await;
    let department = unit(&pool, actor, at, false).await;
    hire_someone(&pool, actor.org).await;
    let person: Uuid = sqlx::query_scalar("SELECT id FROM employees WHERE org_id = $1")
        .bind(actor.org.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
    let key = KEY.parse().unwrap();
    for scope in [None, Some(at.0), Some(at.1), Some(department), Some(person)] {
        store.list_live_effective(actor.org, scope).await.unwrap();
        store.history(actor.org, key, scope).await.unwrap();
    }
    for scope in [at.0, at.1, own] {
        let mut cmd = change(json!(20), None);
        cmd.scope_entity_id = Some(scope);
        let plan = store.plan_setting(actor, cmd.clone(), |_| Ok(())).await;
        let saved = store
            .change_setting(actor, cmd, None, audit(), |_| Ok(()))
            .await;
        if scope != own {
            plan.unwrap();
            saved.unwrap();
            continue;
        }
        assert_eq!(code(plan), "setting_scope_unknown");
        assert_eq!(code(saved), "setting_scope_unknown");
    }
    let listed = store.list_live_effective(actor.org, Some(own)).await;
    assert_eq!(code(listed), "setting_scope_unknown");

    // One planned there before was going to reach nobody: no colleague is asked to look at it.
    go_live(&pool, actor).await;
    sqlx::query(
        "INSERT INTO tenant_setting_overrides (org_id, scope_entity_id, key, value, effective_from, set_by, reason_code) \
         VALUES ($1, $2, $3, '60', now() + interval '3 days', $4, 'X')",
    )
    .bind(actor.org.as_uuid())
    .bind(own)
    .bind(KEY)
    .bind(actor.user.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(asked(&store, actor).await, 0);
}
