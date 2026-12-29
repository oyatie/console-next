// SPDX-License-Identifier: LicenseRef-Proprietary
//! Changes that have not started yet, through the runtime role: taking one back, a tightening that
//! ends the looser ones, who is shown them, and what a change behind another one is measured against.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod settings_support;
use console_kernel_core::KernelError;
use console_platform_db::{DbError, with_org_conn};
use console_settings_adapter_postgres::{
    PgSettingsError, PgSettingsStore, PlannedLoosening, planned_loosenings_in_tx,
};
use console_settings_application::{Actor, ChangeSetting, SettingChangeView};
use console_settings_domain::{Direction, SettingKey};
use serde_json::{Value, json};
use settings_support::*;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

fn in_days(days: i64) -> Option<OffsetDateTime> {
    Some(OffsetDateTime::now_utc() + Duration::days(days))
}

async fn save(store: &PgSettingsStore, actor: Actor, cmd: ChangeSetting) -> SettingChangeView {
    store
        .change_setting(actor, cmd, None, audit(), |_| Ok(()))
        .await
        .unwrap()
}

/// A tenant after go-live with 60 days planned for tomorrow and 30 in force.
async fn with_a_planned_loosening(pool: &PgPool) -> (Actor, PgSettingsStore, Uuid) {
    let (actor, store) = tenant(pool).await;
    hire_someone(pool, actor.org).await;
    go_live(pool, actor).await;
    let planned = save(&store, actor, change(json!(60), None)).await;
    assert_eq!(planned.direction, Direction::Loosen);
    (actor, store, planned.id)
}

async fn scheduled(store: &PgSettingsStore, actor: Actor) -> Vec<(Uuid, Option<String>)> {
    let listed = store.list_live_effective(actor.org, None).await.unwrap();
    listed
        .items
        .into_iter()
        .filter(|item| item.key.as_str() == KEY)
        .flat_map(|item| item.scheduled)
        .map(|row| (row.id, row.set_by_name))
        .collect()
}

async fn cancelled_events(pool: &PgPool, actor: Actor) -> Vec<(String, Value)> {
    sqlx::query_as(
        "SELECT target_id, before_snap FROM audit_events
          WHERE org_id = $1 AND action = 'settings.override_cancel' ORDER BY target_id",
    )
    .bind(actor.org.as_uuid())
    // rls-arming: ok test assertion reads as owner
    .fetch_all(pool)
    .await
    .unwrap()
}

/// What somebody else who may change settings is shown.
async fn shown(store: &PgSettingsStore, actor: Actor, reader: Uuid) -> Vec<PlannedLoosening> {
    with_org_conn::<_, _, PgSettingsError>(store.pool(), actor.org, move |tx| {
        Box::pin(async move {
            planned_loosenings_in_tx(tx.as_mut(), actor.org, reader)
                .await
                .map_err(PgSettingsError::from)
        })
    })
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_planned_change_is_taken_back_once_and_stays_in_the_audit_record(pool: PgPool) {
    let (actor, store, id) = with_a_planned_loosening(&pool).await;
    let listed = scheduled(&store, actor).await;
    assert_eq!(listed[0].0, id);
    assert!(listed[0].1.is_some(), "who planned it");

    let refused = store
        .cancel_planned(actor, (KEY.to_owned(), id), audit(), |_| {
            Err(KernelError::forbidden("denied"))
        })
        .await;
    assert!(
        matches!(refused, Err(PgSettingsError::Domain(e)) if e == KernelError::forbidden("denied"))
    );
    assert_eq!(scheduled(&store, actor).await.len(), 1);

    let cancel = |key: &str| {
        store.cancel_planned(actor, (key.to_owned(), id), audit(), |facts| {
            assert!(!facts.step_up);
            assert_eq!(facts.direction, Direction::Neutral);
            Ok(())
        })
    };
    // The id belongs to the setting it was planned for.
    assert_eq!(
        code(cancel("auth.idle_timeout_minutes").await),
        "setting_planned_gone"
    );
    cancel(KEY).await.unwrap();
    assert!(scheduled(&store, actor).await.is_empty());
    assert_eq!(code(cancel(KEY).await), "setting_planned_gone");

    let events = cancelled_events(&pool, actor).await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, id.to_string());
    assert_eq!(
        (&events[0].1["key"], &events[0].1["value"]),
        (&json!(KEY), &json!(60))
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_that_has_started_cannot_be_taken_back(pool: PgPool) {
    let (actor, store) = tenant(&pool).await;
    let started = save(&store, actor, change(json!(20), None)).await.id;
    let refused = store
        .cancel_planned(actor, (KEY.to_owned(), started), audit(), |_| Ok(()))
        .await;
    assert_eq!(code(refused), "setting_planned_gone");
    // Nor by a statement of the runtime role itself.
    let deleted = with_org_conn::<_, _, DbError>(store.pool(), actor.org, move |tx| {
        Box::pin(async move {
            sqlx::query("DELETE FROM tenant_setting_overrides WHERE id = $1")
                .bind(started)
                .execute(tx.as_mut())
                .await
                .map_err(DbError::Sqlx)
        })
    })
    .await;
    let Err(DbError::Sqlx(sqlx::Error::Database(error))) = deleted else {
        panic!("{deleted:?}")
    };
    assert_eq!(error.code().as_deref(), Some("55000"));
}

/// Every later migration that replaces the table's guard has to carry this on, or a person with a setting of their
/// own can no longer be erased.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_erasure_of_a_person_removes_a_value_that_has_started(pool: PgPool) {
    let (actor, store) = tenant(&pool).await;
    let started = save(&store, actor, change(json!(20), None)).await.id;
    // rls-arming: ok the erasure runs as the owner of its function, as this fixture does
    let removed = async |erasing: &str| {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.pii_destruction', $1, true)")
            .bind(erasing)
            .execute(tx.as_mut())
            .await
            .unwrap();
        sqlx::query("DELETE FROM tenant_setting_overrides WHERE id = $1")
            .bind(started)
            .execute(tx.as_mut())
            .await
            .map(|done| done.rows_affected())
    };
    let refused = removed("off").await.unwrap_err();
    let refused = refused.as_database_error().and_then(|error| error.code());
    assert_eq!(refused.as_deref(), Some("55000"));
    assert_eq!(removed("on").await.unwrap(), 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tightening_ends_the_looser_value_planned_for_its_place(pool: PgPool) {
    let (actor, store, id) = with_a_planned_loosening(&pool).await;
    // Stricter than the new value: it stays.
    let kept = save(&store, actor, change(json!(10), in_days(3))).await.id;

    let preview = store
        .plan_setting(actor, change(json!(20), None), |_| Ok(()))
        .await
        .unwrap();
    assert_eq!(
        preview.ends.len(),
        0,
        "10 was entered after 60 and ended it"
    );
    assert_eq!(scheduled(&store, actor).await[0].0, kept);
    let events = cancelled_events(&pool, actor).await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, id.to_string());

    let again = save(&store, actor, change(json!(60), None)).await.id;
    let preview = store
        .plan_setting(actor, change(json!(20), None), |_| Ok(()))
        .await
        .unwrap();
    let ends: Vec<_> = preview.ends.iter().map(|row| row.id).collect();
    assert_eq!(ends, [again]);
    assert_eq!(
        scheduled(&store, actor).await.len(),
        2,
        "a preview ends nothing"
    );

    let tightened = save(&store, actor, change(json!(20), None)).await;
    assert_eq!(tightened.direction, Direction::Tighten);
    let left: Vec<_> = scheduled(&store, actor).await;
    assert_eq!(left.iter().map(|row| row.0).collect::<Vec<_>>(), [kept]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn others_are_shown_every_planned_value_looser_than_today_or_than_the_one_before(
    pool: PgPool,
) {
    let (actor, store, first) = with_a_planned_loosening(&pool).await;
    assert!(
        shown(&store, actor, *actor.user.as_uuid()).await.is_empty(),
        "who planned it knows"
    );
    let reader = Uuid::new_v4();
    let rows = shown(&store, actor, reader).await;
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].id, rows[0].scope_entity_id), (first, None));
    assert_eq!(rows[0].key, KEY.parse::<SettingKey>().unwrap());
    assert!(rows[0].resource_entities.is_empty());
    assert!(!rows[0].set_by_name.is_empty());

    // Stricter than the 60 planned before it, looser than the 30 in force.
    let second = save(&store, actor, change(json!(45), in_days(3))).await;
    assert_eq!(second.direction, Direction::Loosen);
    let ids = |rows: Vec<PlannedLoosening>| rows.iter().map(|row| row.id).collect::<Vec<_>>();
    assert_eq!(ids(shown(&store, actor, reader).await), [first, second.id]);
    // Taking the first back leaves the second in view.
    store
        .cancel_planned(actor, (KEY.to_owned(), first), audit(), |_| Ok(()))
        .await
        .unwrap();
    assert_eq!(ids(shown(&store, actor, reader).await), [second.id]);
    // A stricter one is nobody's concern.
    save(&store, actor, change(json!(10), None)).await;
    assert!(shown(&store, actor, reader).await.is_empty());
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn workers_consent_to_a_value_worse_than_today_even_behind_a_worse_planned_one(pool: PgPool) {
    let (actor, store) = tenant(&pool).await;
    hire_someone(&pool, actor.org).await;
    // rls-arming: ok test fixture seeds as owner during setup
    sqlx::query("UPDATE employees SET hire_on = '2020-01-01', employment_status = 'ACTIVE'")
        .execute(&pool)
        .await
        .unwrap();
    let months = |value: i64, at, worker_consent| ChangeSetting {
        key: "hr.fixed_term_limit_months".to_owned(),
        worker_consent,
        ..change(json!(value), at)
    };
    save(&store, actor, months(12, None, false)).await;
    go_live(&pool, actor).await;
    save(&store, actor, months(24, in_days(2), true)).await;

    let plan = store
        .plan_setting(actor, months(18, in_days(3), false), |_| Ok(()))
        .await
        .unwrap();
    assert!(plan.requires.worker_consent, "12 months hold today");
    assert_eq!(plan.reaches.disfavored_people_count, 1);
    let refused = store
        .change_setting(actor, months(18, in_days(3), false), None, audit(), |_| {
            Ok(())
        })
        .await;
    assert_eq!(code(refused), "setting_worker_consent_required");
    let saved = save(&store, actor, months(18, in_days(3), true)).await;
    let said: Option<bool> = sqlx::query_scalar(
        "SELECT (after_snap->>'worker_consent')::boolean FROM audit_events WHERE target_id = $1",
    )
    .bind(saved.id.to_string())
    // rls-arming: ok test assertion reads as owner
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        said,
        Some(true),
        "the record keeps that consent was confirmed"
    );
}
