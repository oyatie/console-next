// SPDX-License-Identifier: LicenseRef-Proprietary
//! During setup an opening date nobody entered (a workplace saved with a blank one records the
//! day it was saved) holds no one: the import places people from their hire date and the
//! workplace opens with its earliest placement. An entered opening date and go-live are as before.

use console_hr_domain::import::detect::WorkbookMappingRequest;
use sqlx::PgPool;

use crate::harness::{decisions, importer, table};
use crate::r3_opening::OPENING_HEADERS;

/// The only person who may decide: a correction or rollback in setup applies at once.
const SOLO: console_hr_adapter_postgres::corrections::SecondPersonContext =
    console_hr_adapter_postgres::corrections::SecondPersonContext {
        other_eligible_holders: 0,
        sole_holder_refuse: false,
        routed: false,
    };

/// The day the tenant's clock reads: what the workplace add sheet sends as the opening date when
/// nobody enters one.
async fn today(i: &crate::harness::Importer) -> String {
    sqlx::query_scalar("SELECT entity_today()::text")
        .fetch_one(&i.owner)
        .await
        .unwrap()
}

/// A certified employer incorporated and opened on `employer` with one workplace, created
/// through the entity store as the add sheet saves it, its opening date `opened_on`.
async fn workplace_opened(
    i: &crate::harness::Importer,
    (employer, opened_on): (&str, &str),
) -> uuid::Uuid {
    use crate::entity_fixture::{certificate, cmd, corporation, port, workplace_from};
    let actor = crate::file_place::actor(i);
    let store = console_entity_adapter_postgres::PgEntityStore::new(i.f.rt.clone());
    let mut corporation = corporation(crate::file_place::ENTITY, "000211-0006241");
    corporation.incorporated_on = Some(employer.into());
    let entity = (store.create_entity(&cmd(&actor), corporation))
        .await
        .unwrap()
        .record
        .id;
    let mut certificate = certificate("000-81-00009");
    certificate.opened_on = Some(employer.into());
    let registration = store
        .create_registration(&cmd(&actor), entity, certificate)
        .await
        .unwrap()
        .record
        .id;
    let mut input = workplace_from(registration, crate::file_place::SITE);
    input.input.opened_on = Some(opened_on.into());
    store
        .create_workplace(&cmd(&actor), entity, input, port())
        .await
        .unwrap()
        .record
        .id
}

/// One person hired on 2024-09-01 at the workplace: the run, its opening-date notes as
/// `(row, value)`, and its digest.
async fn hired_2024(
    i: &crate::harness::Importer,
    workplace: uuid::Uuid,
) -> (uuid::Uuid, Vec<(Option<i32>, Option<String>)>, String) {
    let site = crate::file_place::SITE;
    let row: &[&str] = &["HIRED-1", "Hana Kim", "2024-09-01", "", site];
    let roster = [table("Roster", 0, &[&OPENING_HEADERS, row])];
    let request = WorkbookMappingRequest::default();
    let run = i
        .preview("roster.xlsx", &roster, &request)
        .await
        .unwrap()
        .run_id;
    let mut answers = decisions();
    answers.workplace_map.insert(site.into(), Some(workplace));
    let plan = i.dry_run(run, answers).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    let notes = (plan.review.items.iter())
        .filter(|item| item.reason == "workplace_not_open_on_date")
        .map(|item| (item.row, item.value.clone()))
        .collect();
    (run, notes, plan.dry_run_digest)
}

/// `(placement start, the workplace's opening)` of the workplace's one person.
async fn placed_and_opened(
    i: &crate::harness::Importer,
    workplace: uuid::Uuid,
) -> (String, String) {
    sqlx::query_as(
        "SELECT a.valid_from::text, entity_workplace_opens_on($2)::text FROM employment_assignments a \
         WHERE a.org_id = $1 AND a.workplace_id = $2 AND a.superseded_at IS NULL",
    )
    .bind(i.org())
    .bind(workplace)
    .fetch_one(&i.owner)
    .await
    .unwrap()
}

/// During setup a workplace whose opening date nobody entered (the add sheet sent the day it was
/// saved) has no known opening: the import places people from their hire date with no note,
/// and the workplace then opens with its earliest placement. A rollback takes that back.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn during_setup_a_workplace_saved_without_its_opening_date_places_from_the_hire_date(
    pool: PgPool,
) {
    let i = importer(pool).await;
    let saved = today(&i).await;
    let workplace = workplace_opened(&i, ("2020-03-02", &saved)).await;
    let (run, notes, digest) = hired_2024(&i, workplace).await;
    assert_eq!(notes, [], "no opening date was entered: nothing to note");
    let before_apply = now(&i).await;
    i.apply(run, &digest).await.unwrap();
    let hired = "2024-09-01".to_owned();
    assert_eq!(
        placed_and_opened(&i, workplace).await,
        (hired.clone(), hired),
        "placed from the hire date, and the workplace opens with its earliest placement"
    );
    assert_eq!(opened_as_known(&i, workplace, before_apply).await, saved);
    let before_rollback = now(&i).await;
    let principal = i.f.principal.clone();
    let preview = (i.f.hr.preview_import_rollback(principal.clone(), run))
        .await
        .unwrap();
    let body = console_hr_adapter_postgres::import::rollback::RollbackRequest {
        preview_digest: preview.preview_digest,
        acknowledged: true,
        reason_code: Some("WRONG_FILE".into()),
        note: None,
        step_up: None,
    };
    (i.f.hr.rollback_import(principal, run, body, None, SOLO))
        .await
        .unwrap();
    let opened: String = sqlx::query_scalar("SELECT entity_workplace_opens_on($1)::text")
        .bind(workplace)
        .fetch_one(&i.owner)
        .await
        .unwrap();
    assert_eq!(
        opened, saved,
        "the rolled-back placement no longer opens the workplace"
    );
    let known = opened_as_known(&i, workplace, before_rollback).await;
    assert_eq!(
        known, "2024-09-01",
        "as known before the rollback, the placement opened it"
    );
}

async fn now(i: &crate::harness::Importer) -> time::OffsetDateTime {
    sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&i.owner)
        .await
        .unwrap()
}

/// The workplace's opening as it was known at `known_at`.
async fn opened_as_known(
    i: &crate::harness::Importer,
    workplace: uuid::Uuid,
    known_at: time::OffsetDateTime,
) -> String {
    sqlx::query_scalar("SELECT entity_workplace_opens_on($1, $2)::text")
        .bind(workplace)
        .bind(known_at)
        .fetch_one(&i.owner)
        .await
        .unwrap()
}

/// During setup an opening date a person entered still holds: a person hired before it is noted, and
/// placed from the opening.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn during_setup_an_entered_later_opening_date_is_noted_and_starts_the_placement(
    pool: PgPool,
) {
    let i = importer(pool).await;
    let workplace = workplace_opened(&i, ("2020-03-02", "2025-03-04")).await;
    let (run, notes, digest) = hired_2024(&i, workplace).await;
    assert_eq!(notes, [(Some(2), Some("2025-03-04".to_owned()))]);
    i.apply(run, &digest).await.unwrap();
    let opened = "2025-03-04".to_owned();
    assert_eq!(
        placed_and_opened(&i, workplace).await,
        (opened.clone(), opened)
    );
}

/// After go-live the opening date on record holds whoever entered it: a person hired before
/// it is noted and placed from it, as before.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_workplace_saved_without_its_opening_date_still_notes_and_starts_there(
    pool: PgPool,
) {
    let i = importer(pool).await;
    let saved = today(&i).await;
    let workplace = workplace_opened(&i, ("2020-03-02", &saved)).await;
    i.operating().await;
    let (run, notes, digest) = hired_2024(&i, workplace).await;
    assert_eq!(notes, [(Some(2), Some(saved.clone()))]);
    i.apply(run, &digest).await.unwrap();
    assert_eq!(
        placed_and_opened(&i, workplace).await,
        (saved.clone(), saved)
    );
}

/// During setup an employer whose dates are the day it was saved holds no one either, and a hire
/// date corrected earlier moves the placement and the opening with it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn during_setup_a_hire_date_corrected_earlier_moves_the_placement_and_the_opening(
    pool: PgPool,
) {
    use time::format_description::well_known::Rfc3339;
    let i = importer(pool).await;
    let saved = today(&i).await;
    let workplace = workplace_opened(&i, (&saved, &saved)).await;
    let (run, notes, digest) = hired_2024(&i, workplace).await;
    assert_eq!(notes, []);
    i.apply(run, &digest).await.unwrap();
    let hired = "2024-09-01".to_owned();
    assert_eq!(
        placed_and_opened(&i, workplace).await,
        (hired.clone(), hired)
    );
    let (employee, _, _) = i.person("Hana Kim").await;
    let updated_at: time::OffsetDateTime =
        sqlx::query_scalar("SELECT updated_at FROM employees WHERE id = $1")
            .bind(employee)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    let body = serde_json::from_value(serde_json::json!({
        "expected_updated_at": updated_at.format(&Rfc3339).unwrap(),
        "changes": {"hire_date": "2024-03-01"}, "reason_code": "DATA_ENTRY_ERROR",
    }))
    .unwrap();
    let passkeys = console_platform_test_support::soft_passkey::passkey_service();
    (i.f.hr
        .correct_employee(i.f.principal.clone(), &passkeys, employee, body, SOLO))
    .await
    .unwrap();
    let corrected = "2024-03-01".to_owned();
    assert_eq!(
        placed_and_opened(&i, workplace).await,
        (corrected.clone(), corrected)
    );
}
