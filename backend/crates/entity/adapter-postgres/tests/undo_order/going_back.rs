// SPDX-License-Identifier: LicenseRef-Proprietary
//! The way back through setup batches: which one goes first, what stops it, and who is told.

use super::*;
use console_entity_application::{Actor, EntityScope};

/// The batch the list says to undo before `batch`.
async fn first(f: &Fixture, batch: Uuid) -> Value {
    let org = f.store.list_org_setup_batches(&f.actor).await.unwrap();
    if org.iter().any(|b| b.id == batch) {
        return row(&org, batch)["undo_first"].clone();
    }
    let entity = f.store.list_entity_setup_batches(&f.actor).await.unwrap();
    row(&entity, batch)["undo_first"].clone()
}

async fn refused(f: &Fixture, batch: Uuid) -> String {
    let error = f
        .store
        .undo_entity_setup_batch(&cmd(&f.actor), batch, port())
        .await
        .unwrap_err();
    code(error).0.to_string()
}

/// One batch that gives legal entity A `capital` from `ahead` days after today.
async fn capital(f: &Fixture, ahead: i32, capital: i64) -> Uuid {
    let mut batch = sheet(f).await;
    let mut revise = batch.ops.remove(2);
    revise.entity.as_mut().unwrap().capital_won = Some(capital);
    batch.ops = vec![revise];
    batch.effective_from = sqlx::query_scalar("SELECT (entity_today() + $1)::text")
        .bind(ahead)
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    import(f, batch).await.0
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_batch_names_only_the_change_that_stands_in_its_way(owner: PgPool) {
    let f = fixture(&owner).await;
    let (made, unit) = apply(&f, under_workplace("a", "Production", f.head)).await;
    let rename = OrgSetupOp::Rename {
        org_unit_id: Some(unit),
        expected_version: Some(1),
        name: Some("Assembly".into()),
    };
    let (renamed, _) = apply(&f, rename).await;
    let (unrelated, _) = apply(&f, under_workplace("b", "General affairs", f.head)).await;
    assert_eq!(
        first(&f, made).await,
        json!(renamed),
        "never the newest one"
    );
    assert_eq!(first(&f, unrelated).await, Value::Null);

    // The way back starts at the end: the team below goes before the rename's own turn.
    let (below, team) = apply(&f, create("Line 1", unit)).await;
    let (last, _) = apply(&f, create("Shift 1", team)).await;
    assert_eq!(first(&f, made).await, json!(last));
    undo(&f, last).await;
    assert_eq!(first(&f, made).await, json!(below));
    person(&owner, &f.store, &f.actor, (f.entity, f.head, team), "q1").await;
    assert_eq!(
        first(&f, made).await,
        Value::Null,
        "no undo clears a team that holds people"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_cannot_go_back_under_a_dissolved_one(owner: PgPool) {
    let f = fixture(&owner).await;
    let (_, old) = apply(&f, under_workplace("a", "Old parent", f.head)).await;
    let (_, team) = apply(&f, create("Team", old)).await;
    let moving = OrgSetupOp::Move {
        org_unit_id: Some(team),
        expected_version: Some(1),
        parent: OrgParent {
            workplace_id: Some(f.branch),
            ..OrgParent::default()
        },
    };
    let (moved, _) = apply(&f, moving).await;
    assert_eq!(org_waits(&f, moved).await, Value::Null);
    let dissolve = OrgSetupOp::Dissolve {
        org_unit_id: Some(old),
        expected_version: Some(1),
    };
    let (dissolved, _) = apply(&f, dissolve).await;
    assert_eq!(org_waits(&f, moved).await, json!("PARENT"));
    assert_eq!(first(&f, moved).await, json!(dissolved));
    let error = f
        .store
        .undo_org_setup_batch(&cmd(&f.actor), moved, port())
        .await
        .unwrap_err();
    assert_eq!(code(error).0, "undo_conflict");

    // A reader of the new workplace alone is not told what stands at the other one.
    let there = Actor {
        scope: EntityScope::Only(vec![f.branch]),
        ..f.actor.clone()
    };
    let seen = f.store.list_org_setup_batches(&there).await.unwrap();
    let seen = row(&seen, moved);
    assert_eq!(seen["undo_blocked_by"], json!("OTHER"));
    assert_eq!(seen["undo_first"], Value::Null);
    let error = f
        .store
        .undo_org_setup_batch(&cmd(&there), moved, port())
        .await
        .unwrap_err();
    assert_eq!(code(error).0, "undo_blocked");

    undo(&f, dissolved).await;
    undo(&f, moved).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_entity_batch_can_go_once_the_later_one_went(owner: PgPool) {
    let f = fixture(&owner).await;
    let read = async || plain(&f.store.get_entity(&f.actor, f.entity, true).await.unwrap());
    let before = read().await["current"].clone();
    let one = capital(&f, 0, 7).await;
    let two = capital(&f, 1, 9).await;
    assert_eq!(entity_waits(&f, one).await, json!("LATER_CHANGE"));
    assert_eq!(first(&f, one).await, json!(two));
    assert_eq!(refused(&f, one).await, "undo_conflict");
    for batch in [two, one] {
        assert_eq!(entity_waits(&f, batch).await, Value::Null);
        f.store
            .undo_entity_setup_batch(&cmd(&f.actor), batch, port())
            .await
            .unwrap();
    }
    // Later rows of one day replace earlier ones: the last scheduled one is what that day holds.
    let after = read().await;
    let tomorrow = after["scheduled"].as_array().unwrap().last().unwrap();
    assert_eq!(after["current"], before);
    assert_eq!(*tomorrow, before, "on the later day too");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_new_head_office_stands_in_the_way_of_the_one_before(owner: PgPool) {
    let f = fixture(&owner).await;
    let (first_office, _) = import(&f, sheet(&f).await).await;
    assert_eq!(entity_waits(&f, first_office).await, Value::Null);
    sqlx::query("UPDATE legal_entities SET head_office_workplace_id = $2 WHERE id = $1")
        .bind(f.entity)
        .bind(f.head)
        .execute(&owner)
        .await
        .unwrap();
    assert_eq!(entity_waits(&f, first_office).await, json!("LATER_CHANGE"));
    assert_eq!(
        first(&f, first_office).await,
        Value::Null,
        "no batch did it"
    );
    assert_eq!(refused(&f, first_office).await, "undo_conflict");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leaver_is_a_record_and_not_a_person_in_the_way(owner: PgPool) {
    let f = fixture(&owner).await;
    let place = EntitySetupOp {
        legal_entity_id: Some(f.entity),
        workplace: Some(site("West plant")),
        ..op("CREATE_WORKPLACE")
    };
    let (places, plant) = import(&f, only(place)).await;
    let (_, unit) = apply(&f, under_workplace("a", "Welding", plant)).await;
    let (departments, _) = apply(&f, create("Line 2", unit)).await;
    assert_eq!(first(&f, places).await, json!(departments));
    assert_eq!(
        refused(&f, places).await,
        "undo_conflict",
        "never dissolved along"
    );

    let (places, plant) = import(
        &f,
        only(EntitySetupOp {
            legal_entity_id: Some(f.entity),
            workplace: Some(site("South plant")),
            ..op("CREATE_WORKPLACE")
        }),
    )
    .await;
    let unit = sqlx::query_scalar("SELECT org_unit_id FROM org_unit_placements WHERE workplace_id = $1 AND represents_workplace AND valid_to IS NULL")
        .bind(plant)
        .fetch_one(&owner)
        .await
        .unwrap();
    let who = person(&owner, &f.store, &f.actor, (f.entity, plant, unit), "q1").await;
    assert_eq!(entity_waits(&f, places).await, json!("PEOPLE"));
    sqlx::query(
        "UPDATE employees SET employment_status = 'EXITED', exit_on = '2026-03-02' WHERE id = $1",
    )
    .bind(who)
    .execute(&owner)
    .await
    .unwrap();
    assert_eq!(entity_waits(&f, places).await, json!("RECORDS"));
    assert_eq!(refused(&f, places).await, "record_in_use");
}
