// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A workplace change scheduled ahead in an operating tenant: the read carries it as
//! `scheduled`, so the next change names the newest version and applies instead of being
//! refused as stale. A change dated before the scheduled one is refused: that one's full
//! state, recorded without it, would undo it from its day on.

mod common;

use common::*;
use console_entity_adapter_postgres::PgEntityStore;
use console_entity_application::{Actor, Revision, WorkplaceRevision};
use console_entity_domain::workplace::WorkplaceInput;
use serde_json::Value;
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

const ORG: Uuid = Uuid::from_u128(0xA000_0000_0000_0000_0000_0000_0000_5C7D);

async fn today(owner: &PgPool) -> Date {
    sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Seoul')::date")
        .fetch_one(owner)
        .await
        .unwrap()
}

/// The version a client names: the newest it read, in force or scheduled.
fn newest(read: &Value) -> i32 {
    let states =
        std::iter::once(&read["current"]).chain(read["scheduled"].as_array().into_iter().flatten());
    i32::try_from(states.filter_map(|s| s["version"].as_i64()).max().unwrap()).unwrap()
}

fn change(
    reg: Uuid,
    version: i32,
    on: Date,
    reason: &str,
    input: WorkplaceInput,
) -> WorkplaceRevision {
    Revision {
        expected_version: Some(version),
        effective_from: Some(on.to_string()),
        reason_code: Some(reason.into()),
        input: WorkplaceInput {
            registration_id: Some(reg),
            ..input
        },
    }
}

/// An operating tenant with one workplace; returns its entity, registration and workplace.
async fn operating(owner: &PgPool, store: &PgEntityStore, actor: &Actor) -> (Uuid, Uuid, Uuid) {
    let entity = store
        .create_entity(&cmd(actor), corporation("Ganada Corp", "000211-0006241"))
        .await
        .unwrap()
        .record
        .id;
    let reg = store
        .create_registration(&cmd(actor), entity, certificate("000-81-00009"))
        .await
        .unwrap()
        .record
        .id;
    let wp = store
        .create_workplace(
            &cmd(actor),
            entity,
            workplace_from(reg, "Head office"),
            port(),
        )
        .await
        .unwrap()
        .record
        .id;
    set_operating(owner, ORG).await;
    (entity, reg, wp)
}

/// The workplace's full state as recorded, as a revision sends it.
fn recorded(reg: Uuid) -> WorkplaceInput {
    WorkplaceInput {
        status: Some("CONTINUING".into()),
        ..workplace_from(reg, "Head office").input
    }
}

fn renamed(reg: Uuid) -> WorkplaceInput {
    WorkplaceInput {
        name: Some("Seoul office".into()),
        representative_name: Some("Hong Gildong".into()),
        email: Some("office@example.com".into()),
        ..recorded(reg)
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_scheduled_ahead_does_not_block_the_next_change(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG, "W").await;
    let (entity, reg, wp) = operating(&owner, &store, &actor).await;
    let on = today(&owner).await + Duration::days(7);

    let first = store
        .revise_workplace(
            &cmd(&actor),
            wp,
            change(reg, 1, on, "RENAME", renamed(reg)),
            port(),
        )
        .await
        .unwrap();
    let read = serde_json::to_value(&first.record).unwrap();
    let phoned = WorkplaceInput {
        phone: Some("+8225550178".into()),
        ..renamed(reg)
    };
    let second = store
        .revise_workplace(
            &cmd(&actor),
            wp,
            change(reg, newest(&read), on, "CONTACT_CHANGE", phoned),
            port(),
        )
        .await
        .expect("the next change names the scheduled version and applies");

    let read = serde_json::to_value(&second.record).unwrap();
    assert_eq!(read["current"]["version"], 1);
    assert_eq!(read["current"]["name"], "Head office");
    let scheduled = read["scheduled"]
        .as_array()
        .expect("the read carries scheduled revisions");
    let versions: Vec<_> = scheduled
        .iter()
        .map(|s| s["version"].as_i64().unwrap())
        .collect();
    assert_eq!(versions, [2, 3], "oldest first");
    assert_eq!(scheduled[1]["name"], "Seoul office");
    assert_eq!(scheduled[1]["effective_from"], on.to_string());
    assert!(
        scheduled
            .iter()
            .all(|s| !s["before_first_record"].as_bool().unwrap())
    );

    let history: Vec<(i32, Date, String)> = sqlx::query_as(
        "SELECT version, effective_from, name FROM workplace_revisions WHERE workplace_id = $1 ORDER BY version",
    )
    .bind(wp)
    .fetch_all(&owner)
    .await
    .unwrap();
    let kept: Vec<_> = history
        .iter()
        .map(|(v, d, n)| (*v, *d == on, n.as_str()))
        .collect();
    assert_eq!(
        kept,
        [
            (1, false, "Head office"),
            (2, true, "Seoul office"),
            (3, true, "Seoul office")
        ]
    );

    // A reader without the restricted-read permission sees the scheduled states masked, as the one in force.
    let plain = store.get_entity(&actor, entity, false).await.unwrap();
    let plain = serde_json::to_value(&plain.workplaces[0]).unwrap();
    for state in plain["scheduled"].as_array().unwrap() {
        assert_eq!(state["representative_name"], Value::Null);
        assert_eq!(state["email"], Value::Null);
    }
    assert_eq!(plain["scheduled"].as_array().unwrap().len(), 2);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_dated_before_a_scheduled_one_is_refused(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG, "W").await;
    let (_, reg, wp) = operating(&owner, &store, &actor).await;
    let today = today(&owner).await;

    let first = store
        .revise_workplace(
            &cmd(&actor),
            wp,
            change(reg, 1, today + Duration::days(7), "RENAME", renamed(reg)),
            port(),
        )
        .await
        .unwrap();
    let read = serde_json::to_value(&first.record).unwrap();
    let phoned = WorkplaceInput {
        phone: Some("+8225550178".into()),
        ..recorded(reg)
    };
    let err = store
        .revise_workplace(
            &cmd(&actor),
            wp,
            change(reg, newest(&read), today, "CONTACT_CHANGE", phoned),
            port(),
        )
        .await
        .unwrap_err();
    let (_, fields, _) = code(err);
    assert_eq!(
        fields,
        [("effective_from".to_owned(), "workplace_change_scheduled")]
    );
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM workplace_revisions WHERE workplace_id = $1")
            .bind(wp)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(rows, 2, "nothing written");
}
