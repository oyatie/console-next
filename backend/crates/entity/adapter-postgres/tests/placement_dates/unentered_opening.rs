// SPDX-License-Identifier: LicenseRef-Proprietary
//! During setup a workplace saved from the full sheet with a blank opening date is recorded as
//! not entered (its first record in the draft shape), and stays so through go-live until a person
//! enters one; a change meanwhile needs none. After go-live a new workplace needs its opening date.
//! One that went live without its address takes a change to any other fact the same way.
use super::setup_opening::{basis, go_live, today};
use super::*;
use console_entity_application::{CreateWorkplace, Revision};

async fn registration(owner: &PgPool, entity: Uuid) -> Uuid {
    sqlx::query_scalar("SELECT id FROM business_registrations WHERE legal_entity_id = $1")
        .bind(entity)
        .fetch_one(owner)
        .await
        .unwrap()
}

/// The full sheet's create for the world's employer, its opening date left blank.
async fn blank(owner: &PgPool, w: &World) -> CreateWorkplace {
    let mut create = workplace_from(registration(owner, w.entity).await, "Blank");
    create.input.opened_on = None;
    create.is_head_office = Some(false);
    create
}

/// Revises the workplace's whole state as `input`, dated on its latest record.
pub(super) async fn revise(
    owner: &PgPool,
    w: &World,
    id: Uuid,
    input: console_entity_domain::workplace::WorkplaceInput,
) {
    let (version, from): (i32, Date) = sqlx::query_as(
        "SELECT version, effective_from FROM workplace_revisions WHERE workplace_id = $1 \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(id)
    .fetch_one(owner)
    .await
    .unwrap();
    let rev = Revision {
        expected_version: Some(version),
        effective_from: Some(from.to_string()),
        reason_code: Some("CORRECTION".into()),
        input: console_entity_domain::workplace::WorkplaceInput {
            status: Some("CONTINUING".into()),
            ..input
        },
    };
    w.store
        .revise_workplace(&cmd(&w.actor), id, rev, port())
        .await
        .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_saved_in_setup_without_an_opening_date_stays_not_entered_until_one_is(
    owner: PgPool,
) {
    let w = world(&owner, "2020-03-02", "2021-05-01").await;
    let create = blank(&owner, &w).await;
    let id = w
        .store
        .create_workplace(&cmd(&w.actor), w.entity, create.clone(), port())
        .await
        .unwrap()
        .record
        .id;
    let shape: (Option<Date>, String, bool, Date) = sqlx::query_as(
        "SELECT r.opened_on, r.change_mode, w.needs_confirmation, r.effective_from \
         FROM workplaces w JOIN workplace_revisions r ON r.workplace_id = w.id WHERE w.id = $1",
    )
    .bind(id)
    .fetch_one(&owner)
    .await
    .unwrap();
    let saved = today(&owner).await;
    assert_eq!(shape, (None, "MIGRATION".into(), false, saved));
    assert_eq!(basis(&w, id).await.0, "NOT_ENTERED");
    go_live(&owner, &w.actor).await;
    assert_eq!(basis(&w, id).await.0, "NOT_ENTERED");
    let renamed = console_entity_domain::workplace::WorkplaceInput {
        name: Some("Blank Plant".into()),
        ..create.input.clone()
    };
    revise(&owner, &w, id, renamed.clone()).await;
    assert_eq!(basis(&w, id).await.0, "NOT_ENTERED");
    let opened = console_entity_domain::workplace::WorkplaceInput {
        opened_on: Some("2015-03-02".into()),
        ..renamed
    };
    revise(&owner, &w, id, opened).await;
    assert_eq!(basis(&w, id).await.0, "ENTERED");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_new_workplace_still_needs_its_opening_date(owner: PgPool) {
    let w = world(&owner, "2020-03-02", "2021-05-01").await;
    go_live(&owner, &w.actor).await;
    let create = blank(&owner, &w).await;
    let refused = w
        .store
        .create_workplace(&cmd(&w.actor), w.entity, create, port())
        .await
        .unwrap_err();
    assert!(
        code(refused)
            .1
            .contains(&("opened_on".to_owned(), "required")),
        "the opening date is still required"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_live_without_its_address_takes_a_change_to_another_fact(owner: PgPool) {
    let w = world(&owner, "2020-03-02", "2021-05-01").await;
    let mut create = blank(&owner, &w).await;
    create.input.registration_id = None;
    create.input.same_address_as_registration = false;
    create.input.opened_on = Some("2020-03-02".into());
    let id = w
        .store
        .create_workplace(&cmd(&w.actor), w.entity, create.clone(), port())
        .await
        .unwrap()
        .record
        .id;
    // Go-live confirms every workplace people can be placed at.
    sqlx::query("UPDATE workplaces SET needs_confirmation = false WHERE id = $1")
        .bind(id)
        .execute(&owner)
        .await
        .unwrap();
    go_live(&owner, &w.actor).await;
    let opened = console_entity_domain::workplace::WorkplaceInput {
        opened_on: Some("2019-05-01".into()),
        ..create.input.clone()
    };
    revise(&owner, &w, id, opened.clone()).await;
    let phoned = console_entity_domain::workplace::WorkplaceInput {
        phone: Some("+8225550177".into()),
        ..opened
    };
    revise(&owner, &w, id, phoned).await;
    let kept: (Option<Date>, Option<String>, Option<Uuid>, bool) = sqlx::query_as(
        "SELECT r.opened_on, r.phone, r.address_id, w.needs_confirmation \
         FROM workplaces w JOIN workplace_revisions r ON r.workplace_id = w.id WHERE w.id = $1 \
         ORDER BY r.version DESC LIMIT 1",
    )
    .bind(id)
    .fetch_one(&owner)
    .await
    .unwrap();
    let opened = Date::from_calendar_date(2019, time::Month::May, 1).unwrap();
    assert_eq!(
        kept,
        (Some(opened), Some("+8225550177".into()), None, false)
    );
}
