// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! What a setup batch still waits for before its undo: later work goes first, last in, first out.

mod common;
#[path = "undo_order/going_back.rs"]
mod going_back;
mod sheet_support;

use common::*;
use console_entity_application::{EntitySetupBatch, EntitySetupOp, OrgParent, OrgSetupOp};
use serde_json::{Value, json};
use sheet_support::*;
use sqlx::PgPool;
use uuid::Uuid;

async fn org_waits(f: &Fixture, batch: Uuid) -> Value {
    waits(
        &f.store.list_org_setup_batches(&f.actor).await.unwrap(),
        batch,
    )
}

async fn entity_waits(f: &Fixture, batch: Uuid) -> Value {
    waits(
        &f.store.list_entity_setup_batches(&f.actor).await.unwrap(),
        batch,
    )
}

fn waits(rows: &impl serde::Serialize, batch: Uuid) -> Value {
    row(rows, batch)["undo_blocked_by"].clone()
}

fn row(rows: &impl serde::Serialize, batch: Uuid) -> Value {
    let rows = serde_json::to_value(rows).unwrap();
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == batch.to_string());
    row.unwrap().clone()
}

fn create(name: &str, under: Uuid) -> OrgSetupOp {
    OrgSetupOp::Create {
        client_ref: None,
        name: Some(name.into()),
        parent: OrgParent {
            parent_org_unit_id: Some(under),
            ..OrgParent::default()
        },
        code: None,
        head_employee_id: None,
    }
}

async fn apply(f: &Fixture, op: OrgSetupOp) -> (Uuid, Uuid) {
    let done = f
        .store
        .apply_org_setup_batch(&cmd(&f.actor), vec![op], port())
        .await
        .unwrap();
    (done.batch_id, done.units[0].org_unit_id)
}

async fn undo(f: &Fixture, batch: Uuid) {
    f.store
        .undo_org_setup_batch(&cmd(&f.actor), batch, port())
        .await
        .unwrap();
}

fn only(op: EntitySetupOp) -> EntitySetupBatch {
    EntitySetupBatch {
        ops: vec![op],
        ..EntitySetupBatch::default()
    }
}

async fn import(f: &Fixture, mut batch: EntitySetupBatch) -> (Uuid, Uuid) {
    batch.dry_run = true;
    batch.preview_digest = Some(run(f, batch.clone()).await.preview_digest);
    batch.dry_run = false;
    let done = run(f, batch).await;
    (done.batch_id.unwrap(), done.items[0].target_id.unwrap())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_batch_names_what_has_to_go_before_it(owner: PgPool) {
    let f = fixture(&owner).await;
    let (made, unit) = apply(&f, under_workplace("a", "Quality", f.head)).await;
    assert_eq!(
        org_waits(&f, made).await,
        Value::Null,
        "nothing came after it"
    );

    let (below, _) = apply(&f, create("Incoming", unit)).await;
    assert_eq!(org_waits(&f, made).await, json!("DEPARTMENTS"));
    assert_eq!(org_waits(&f, below).await, Value::Null);
    undo(&f, below).await;
    assert_eq!(
        org_waits(&f, below).await,
        Value::Null,
        "an undone batch waits for nothing"
    );

    let rename = OrgSetupOp::Rename {
        org_unit_id: Some(unit),
        expected_version: Some(1),
        name: Some("Assurance".into()),
    };
    let (renamed, _) = apply(&f, rename).await;
    assert_eq!(org_waits(&f, made).await, json!("LATER_CHANGE"));
    undo(&f, renamed).await;
    assert_eq!(
        org_waits(&f, made).await,
        Value::Null,
        "the unit holds what the batch left again"
    );

    person(&owner, &f.store, &f.actor, (f.entity, f.head, unit), "q1").await;
    assert_eq!(org_waits(&f, made).await, json!("PEOPLE"));

    set_operating(&owner, ORG).await;
    assert_eq!(
        org_waits(&f, made).await,
        Value::Null,
        "after go-live nothing is undone"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_entity_or_workplace_batch_names_what_has_to_go_before_it(owner: PgPool) {
    let f = fixture(&owner).await;
    let entity = EntitySetupOp {
        entity: Some(corporation("Second Co", "000111-1234560")),
        ..op("CREATE_ENTITY")
    };
    let (entities, second) = import(&f, only(entity)).await;
    assert_eq!(entity_waits(&f, entities).await, Value::Null);

    let place = EntitySetupOp {
        legal_entity_id: Some(second),
        workplace: Some(site("East plant")),
        ..op("CREATE_WORKPLACE")
    };
    let (places, plant) = import(&f, only(place)).await;
    assert_eq!(entity_waits(&f, entities).await, json!("WORKPLACES"));
    assert_eq!(entity_waits(&f, places).await, Value::Null);

    let (departments, unit) = apply(&f, under_workplace("a", "Assembly", plant)).await;
    assert_eq!(entity_waits(&f, places).await, json!("DEPARTMENTS"));
    assert_eq!(entity_waits(&f, entities).await, json!("WORKPLACES"));
    person(&owner, &f.store, &f.actor, (second, plant, unit), "q1").await;
    assert_eq!(entity_waits(&f, places).await, json!("DEPARTMENTS"));
    assert_eq!(org_waits(&f, departments).await, json!("PEOPLE"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_entity_batch_waits_for_people_and_for_later_edits(owner: PgPool) {
    let f = fixture(&owner).await;
    let (first, _) = import(&f, sheet(&f).await).await;
    let mut again = sheet(&f).await;
    let mut revise = again.ops.remove(2);
    revise.entity.as_mut().unwrap().capital_won = Some(700_000_000);
    again.ops = vec![revise];
    let (second, _) = import(&f, again).await;
    assert_eq!(entity_waits(&f, first).await, json!("LATER_CHANGE"));
    assert_eq!(entity_waits(&f, second).await, Value::Null);

    let place = EntitySetupOp {
        legal_entity_id: Some(f.entity),
        workplace: Some(site("West plant")),
        ..op("CREATE_WORKPLACE")
    };
    let (places, plant) = import(&f, only(place)).await;
    let unit = sqlx::query_scalar("SELECT org_unit_id FROM org_unit_placements WHERE workplace_id = $1 AND represents_workplace AND valid_to IS NULL")
        .bind(plant)
        .fetch_one(&owner)
        .await
        .unwrap();
    person(&owner, &f.store, &f.actor, (f.entity, plant, unit), "q1").await;
    assert_eq!(entity_waits(&f, places).await, json!("PEOPLE"));
}
