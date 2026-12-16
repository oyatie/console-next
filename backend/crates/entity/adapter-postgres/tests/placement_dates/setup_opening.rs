// SPDX-License-Identifier: LicenseRef-Proprietary
//! During setup an opening date nobody entered (a workplace saved with a blank one records the
//! day it was saved) holds no placement: a hand placement, a move and an initial placement start
//! on their own date, and the workplace opens with its earliest placement. After go-live the
//! opening holds again.
use super::*;
use console_entity_adapter_postgres::employment_hire::initial_placement_start;

fn hired() -> Date {
    Date::from_calendar_date(2024, Month::September, 1).unwrap()
}

/// The day the tenant's clock reads: what the add sheet records for a blank opening date.
pub(super) async fn today(owner: &PgPool) -> Date {
    sqlx::query_scalar("SELECT entity_today()")
        .fetch_one(owner)
        .await
        .unwrap()
}

async fn opens_on(owner: &PgPool, workplace: Uuid) -> Option<Date> {
    sqlx::query_scalar("SELECT entity_workplace_opens_on($1)")
        .bind(workplace)
        .fetch_one(owner)
        .await
        .unwrap()
}

/// The tenant goes live as the go-live command records it.
pub(super) async fn go_live(owner: &PgPool, actor: &Actor) {
    let mut tx = owner.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(actor.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    // rls-arming: ok test fixture records go-live as owner
    sqlx::query(
        "UPDATE tenant_phase SET phase = 'OPERATING', go_live_at = now(), go_live_by = $1, \
         go_live_preview_digest = repeat('0', 64) WHERE org_id = $2",
    )
    .bind(*actor.user.as_uuid())
    .bind(*actor.org.as_uuid())
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn moved(owner: &PgPool, w: &World, person: Uuid, on: Date) -> Result<(), KernelError> {
    let mut tx = owner.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(w.actor.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let target = MoveTarget {
        legal_entity_id: w.entity,
        workplace_id: w.target,
        group_transfer_id: None,
    };
    move_in_tx(tx.as_mut(), write(&w.actor, person), target, on).await?;
    tx.commit().await.unwrap();
    Ok(())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn during_setup_a_hand_placement_starts_on_the_hire_date_where_nobody_entered_the_opening(
    owner: PgPool,
) {
    let w = world(&owner, "2020-03-02", &today(&owner).await.to_string()).await;
    let first = employee(&owner, &w.actor).await;
    hire(&owner, &w.actor, first, w.target, hired())
        .await
        .unwrap();
    assert_eq!(opens_on(&owner, w.target).await, Some(hired()));
    go_live(&owner, &w.actor).await;
    assert_eq!(opens_on(&owner, w.target).await, Some(hired()));
    let second = employee(&owner, &w.actor).await;
    let early = hire(
        &owner,
        &w.actor,
        second,
        w.target,
        hired().previous_day().unwrap(),
    );
    assert_eq!(
        early.await.unwrap_err().code,
        Some("workplace_not_open_on_date")
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn during_setup_a_move_into_a_workplace_nobody_entered_the_opening_of_starts_on_its_date(
    owner: PgPool,
) {
    let w = world(&owner, "2020-03-02", &today(&owner).await.to_string()).await;
    let person = employee(&owner, &w.actor).await;
    let joined = Date::from_calendar_date(2021, Month::January, 4).unwrap();
    hire(&owner, &w.actor, person, w.source, joined)
        .await
        .unwrap();
    moved(&owner, &w, person, hired()).await.unwrap();
    assert_eq!(opens_on(&owner, w.target).await, Some(hired()));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_initial_placement_starts_on_the_hire_date_during_setup_and_on_the_opening_after(
    owner: PgPool,
) {
    let saved = today(&owner).await;
    let w = world(&owner, "2020-03-02", &saved.to_string()).await;
    let mut conn = owner.acquire().await.unwrap();
    let start = initial_placement_start(&mut conn, w.target, hired()).await;
    assert_eq!(start.unwrap(), hired());
    go_live(&owner, &w.actor).await;
    let start = initial_placement_start(&mut conn, w.target, hired()).await;
    assert_eq!(start.unwrap(), saved);
}

/// `(opened_on_basis, placement_opens_on)` of the workplace as the entity read serves it.
pub(super) async fn basis(w: &World, workplace: Uuid) -> (String, Option<Date>) {
    let records = w
        .store
        .list_entities_at(&w.actor, false, ReadOptions::default());
    let records = records.await.unwrap();
    let read = (records.iter().flat_map(|e| &e.workplaces))
        .find(|p| p.id == workplace)
        .unwrap();
    (read.opened_on_basis.clone(), read.placement_opens_on)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_workplace_read_says_what_its_opening_rests_on(owner: PgPool) {
    let saved = today(&owner).await;
    let w = world(&owner, "2020-03-02", &saved.to_string()).await;
    let entered = |on| ("ENTERED".to_owned(), Some(on));
    let opened = Date::from_calendar_date(2020, Month::March, 2).unwrap();
    assert_eq!(basis(&w, w.source).await, entered(opened));
    assert_eq!(
        basis(&w, w.target).await,
        ("NOT_ENTERED".into(), Some(saved))
    );
    let person = employee(&owner, &w.actor).await;
    hire(&owner, &w.actor, person, w.target, hired())
        .await
        .unwrap();
    let placed = ("EARLIEST_PLACEMENT".to_owned(), Some(hired()));
    assert_eq!(basis(&w, w.target).await, placed.clone());
    // Nobody entered it before go-live either: the earliest placement stays visible as its basis.
    go_live(&owner, &w.actor).await;
    assert_eq!(basis(&w, w.target).await, placed);
}
