// SPDX-License-Identifier: LicenseRef-Proprietary
//! An opening date typed for a workplace is kept, shown and obeyed, whatever else of the workplace
//! is still missing and whenever it was typed: a hire and a team may start on it, never before it.
use super::setup_opening::{go_live, today};
use super::unentered_opening::revise;
use super::*;
use crate::common::under_workplace;
use console_entity_application::CreateWorkplace;
use console_entity_domain::legal_entity::LegalEntityInput;
use console_entity_domain::workplace::WorkplaceInput;
use time::macros::date;

const OPENED: Date = date!(2019 - 03 - 02);

pub(super) fn plant(opened_on: Option<Date>) -> WorkplaceInput {
    WorkplaceInput {
        name: Some("Plant".into()),
        opened_on: opened_on.map(|d| d.to_string()),
        ..WorkplaceInput::default()
    }
}

/// A company in setup known by its name alone, with a workplace known by its name and, when typed,
/// its opening date.
async fn named(owner: &PgPool, opened_on: Option<Date>) -> World {
    let (store, actor) = tenant(owner, Uuid::new_v4(), "typed-opening").await;
    let company = LegalEntityInput {
        name: Some("Named Co.".into()),
        ..LegalEntityInput::default()
    };
    let entity = store.create_entity(&cmd(&actor), company).await.unwrap();
    let entity = entity.record.id;
    let create = CreateWorkplace {
        input: plant(opened_on),
        is_primary: None,
        is_head_office: None,
        default_branch_id: None,
        kind_code: None,
    };
    let command = cmd(&actor);
    let made = store.create_workplace(&command, entity, create, port());
    let id = made.await.unwrap().record.id;
    World {
        store,
        actor,
        entity,
        source: id,
        target: id,
    }
}

/// What the entity read serves: the basis of the opening, the opening typed, and the first day a
/// placement is taken.
pub(super) async fn served(w: &World) -> (String, Option<Date>, Option<Date>) {
    let records = w
        .store
        .list_entities_at(&w.actor, false, ReadOptions::default());
    let records = records.await.unwrap();
    let read = (records.iter().flat_map(|e| &e.workplaces))
        .find(|p| p.id == w.target)
        .unwrap();
    (
        read.opened_on_basis.clone(),
        read.current.as_ref().and_then(|c| c.opened_on),
        read.placement_admits_from,
    )
}

/// A hire the day before `first` is refused and one on it is taken.
pub(super) async fn hires_from(owner: &PgPool, w: &World, first: Date) {
    let early = employee(owner, &w.actor).await;
    let refused = hire(
        owner,
        &w.actor,
        early,
        w.target,
        first.previous_day().unwrap(),
    );
    assert_eq!(
        refused.await.unwrap_err().code,
        Some("workplace_not_open_on_date")
    );
    hire(owner, &w.actor, early, w.target, first).await.unwrap();
}

async fn team(w: &World, name: &str, on: Date) -> Result<Uuid, &'static str> {
    let ops = vec![under_workplace("a", name, w.target)];
    let made = w
        .store
        .apply_org_setup_batch_on(&cmd(&w.actor), ops, Some(on), port())
        .await;
    made.map(|m| m.units[0].org_unit_id)
        .map_err(|e| code(e).1[0].1)
}

/// The day the workplace's own unit starts, how many records it has, and the days it was placed.
async fn site(owner: &PgPool, w: &World) -> (String, i64, Vec<Date>) {
    sqlx::query_as(
        "SELECT min(r.attributes->>'effective_from'), count(DISTINCT r.version), \
           array_agg(DISTINCT p.valid_from) \
         FROM org_unit_placements p JOIN org_unit_revisions r ON r.org_unit_id = p.org_unit_id \
         WHERE p.workplace_id = $1 AND p.represents_workplace",
    )
    .bind(w.target)
    .fetch_one(owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_named_with_its_opening_date_keeps_and_obeys_it(owner: PgPool) {
    let w = named(&owner, Some(OPENED)).await;
    let typed = ("ENTERED".to_owned(), Some(OPENED), Some(OPENED));
    assert_eq!(served(&w).await, typed);
    hires_from(&owner, &w, OPENED).await;
    team(&w, "Line 1", OPENED).await.unwrap();
    assert_eq!(
        site(&owner, &w).await,
        (OPENED.to_string(), 1, vec![OPENED])
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_opening_date_typed_while_the_workplace_awaits_confirmation_is_obeyed(owner: PgPool) {
    let w = named(&owner, None).await;
    assert_eq!(served(&w).await, ("NOT_ENTERED".to_owned(), None, None));
    let saved = today(&owner).await;
    assert_eq!(
        team(&w, "Line 0", OPENED).await,
        Err("org_setup_date_before_parent")
    );

    revise(&owner, &w, w.target, plant(Some(OPENED))).await;
    let typed = ("ENTERED".to_owned(), Some(OPENED), Some(OPENED));
    assert_eq!(served(&w).await, typed);
    hires_from(&owner, &w, OPENED).await;

    let before = OPENED.previous_day().unwrap();
    assert_eq!(
        team(&w, "Line 0", before).await,
        Err("org_setup_date_before_parent")
    );
    assert_eq!(
        site(&owner, &w).await,
        (saved.to_string(), 1, vec![saved]),
        "a refused day moves nothing"
    );
    let line = team(&w, "Line 1", date!(2020 - 01 - 02)).await.unwrap();
    team(&w, "Line 2", OPENED).await.unwrap();
    assert_eq!(
        site(&owner, &w).await,
        (OPENED.to_string(), 2, vec![OPENED, saved]),
        "the place's own unit goes back to the opening once"
    );
    let tree = w.store.org_structure_at(&w.actor, ReadOptions::default());
    let tree = tree.await.unwrap();
    let place = &tree.entities[0].children[0];
    assert_eq!(place.id, w.target);
    assert!(place.children.iter().any(|unit| unit.id == line));
}

/// Typed after the workplace was saved, earlier than its first record, it holds after go-live too.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_earlier_opening_date_typed_later_opens_the_workplace_earlier(owner: PgPool) {
    let w = world(&owner, "2015-03-02", "2021-05-01").await;
    let registration: Uuid =
        sqlx::query_scalar("SELECT registration_id FROM workplaces WHERE id = $1")
            .bind(w.target)
            .fetch_one(&owner)
            .await
            .unwrap();
    let mut input = workplace_from(registration, "Plant").input;
    input.opened_on = Some(OPENED.to_string());
    let drawn_in = |year: i32| {
        let as_of = Some(Date::from_calendar_date(year, time::Month::June, 1).unwrap());
        let then = ReadOptions {
            as_of,
            ..ReadOptions::default()
        };
        let read = w.store.org_structure_at(&w.actor, then);
        async {
            let tree = read.await.unwrap();
            tree.entities[0].children.iter().any(|c| c.id == w.target)
        }
    };
    assert!(!drawn_in(2020).await);
    revise(&owner, &w, w.target, input).await;
    assert_eq!(
        (drawn_in(2018).await, drawn_in(2020).await),
        (false, true),
        "the chart of a day after the opening draws the workplace"
    );
    go_live(&owner, &w.actor).await;
    assert_eq!(served(&w).await.2, Some(OPENED));
    hires_from(&owner, &w, OPENED).await;
}
