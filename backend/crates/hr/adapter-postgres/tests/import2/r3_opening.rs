// SPDX-License-Identifier: LicenseRef-Proprietary
//! The opening-date review: a person placed at a workplace before the day it
//! opens is asked about at the dry run, and the placement starts on the
//! opening day.

use console_hr_domain::import::detect::WorkbookMappingRequest;
use sqlx::PgPool;

use crate::harness::{decisions, importer, table};
use crate::r3_import::headquarters;

/// The headers of the opening-date reviews' rosters.
const OPENING_HEADERS: [&str; 5] = ["사번", "성명", "입사일", "고용형태", "사업장"];

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn regression_an_import_before_workplace_opening_needs_review_and_keeps_the_hire_date(
    pool: PgPool,
) {
    let i = importer(pool).await;
    let workplace = headquarters(&i, "2020-01-01").await;
    // After go-live: during setup the opening date of a workplace awaiting confirmation is a
    // placeholder, and nothing is noted.
    i.operating().await;
    let run = i
        .preview(
            "승계명부.xlsx",
            &[table(
                "명부",
                0,
                &[
                    &OPENING_HEADERS,
                    &["EARLY-1", "김승계", "2016-03-02", "정규직", "본사"],
                    &["OPEN-1", "이개설", "2020-01-01", "정규직", "본사"],
                ],
            )],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let mut answers = decisions();
    answers.workplace_map.insert("본사".into(), Some(workplace));
    let plan = i.dry_run(run, answers).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    let opening_items: Vec<_> = plan
        .review
        .items
        .iter()
        .filter(|item| item.reason == "workplace_not_open_on_date")
        .collect();
    assert_eq!(opening_items.len(), 1, "{:?}", plan.review.items);
    let item = opening_items[0];
    assert!(!item.blocking);
    assert_eq!(item.sheet, "명부");
    assert_eq!(item.row, Some(2));
    assert_eq!(item.cell.as_deref(), Some("C2"));
    assert_eq!(item.field, Some("hire_date"));
    assert_eq!(item.value.as_deref(), Some("2020-01-01"));
    assert!(item.resolution.is_none());
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    let placed: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT e.name, e.hire_date, a.valid_from::text FROM employees e \
         JOIN employment_assignments a ON a.org_id=e.org_id AND a.employee_id=e.id \
         WHERE e.org_id=$1 AND a.workplace_id=$2 AND a.superseded_at IS NULL \
         ORDER BY e.employee_number",
    )
    .bind(i.org())
    .bind(workplace)
    .fetch_all(&i.owner)
    .await
    .unwrap();
    assert_eq!(
        placed,
        vec![
            ("김승계".into(), "2016-03-02".into(), "2020-01-01".into()),
            ("이개설".into(), "2020-01-01".into(), "2020-01-01".into()),
        ]
    );
}

/// A person without a hire date is placed from the day of the apply, so a
/// workplace that opens later gets the review a dated person gets, and the
/// placement starts on the opening day.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_undated_person_at_a_workplace_not_yet_open_needs_review(pool: PgPool) {
    let i = importer(pool).await;
    let opens = (time::OffsetDateTime::now_utc().date() + time::Duration::days(40)).to_string();
    let workplace = headquarters(&i, &opens).await;
    i.operating().await;
    let row: &[&str] = &["LATE-1", "Uma Undated", "", "", "Head office"];
    let roster = [table("Roster", 0, &[&OPENING_HEADERS, row])];
    let request = WorkbookMappingRequest::default();
    let run = i
        .preview("roster.xlsx", &roster, &request)
        .await
        .unwrap()
        .run_id;
    let mut answers = decisions();
    answers
        .workplace_map
        .insert("Head office".into(), Some(workplace));
    let plan = i.dry_run(run, answers).await;
    let opening: Vec<_> = plan
        .review
        .items
        .iter()
        .filter(|item| item.reason == "workplace_not_open_on_date")
        .map(|item| (item.blocking, item.row, item.field, item.value.as_deref()))
        .collect();
    let expected = (false, Some(2), Some("hire_date"), Some(opens.as_str()));
    assert_eq!(opening, [expected], "{:?}", plan.review.items);
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    let from: String = sqlx::query_scalar(
        "SELECT valid_from::text FROM employment_assignments \
         WHERE org_id = $1 AND workplace_id = $2 AND superseded_at IS NULL",
    )
    .bind(i.org())
    .bind(workplace)
    .fetch_one(&i.owner)
    .await
    .unwrap();
    assert_eq!(from, opens);
}

/// During setup the opening date is backfill: two early people at one
/// workplace give one note, not one each.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn during_setup_an_early_workplace_is_noted_once(pool: PgPool) {
    let i = importer(pool).await;
    let workplace = headquarters(&i, "2020-01-01").await;
    // A confirmed opening date: a draft's is a placeholder, and is not noted during setup.
    let mut tx = i.owner.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE workplaces SET needs_confirmation = false, default_branch_id = gen_random_uuid() \
         WHERE id = $1",
    )
    .bind(workplace)
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let roster = [table(
        "Roster",
        0,
        &[
            &OPENING_HEADERS,
            &["EARLY-1", "Early One", "2016-03-02", "", "Head office"],
            &["EARLY-2", "Early Two", "2017-05-02", "", "Head office"],
        ],
    )];
    let request = WorkbookMappingRequest::default();
    let run = i
        .preview("roster.xlsx", &roster, &request)
        .await
        .unwrap()
        .run_id;
    let mut answers = decisions();
    answers
        .workplace_map
        .insert("Head office".into(), Some(workplace));
    let plan = i.dry_run(run, answers).await;
    let notes = plan.review.items.iter();
    let opening = notes
        .filter(|item| item.reason == "workplace_not_open_on_date")
        .count();
    assert_eq!(opening, 1, "{:?}", plan.review.items);
}

/// The day the tenant's clock reads: what the workplace add sheet sends as the 개설일 when
/// nobody enters one.
async fn today(i: &crate::harness::Importer) -> String {
    sqlx::query_scalar("SELECT entity_today()::text")
        .fetch_one(&i.owner)
        .await
        .unwrap()
}

/// A certified employer (incorporated 2020-03-02) with one workplace, created through the
/// entity store as the add sheet saves it, its 개설일 `opened_on`.
async fn workplace_opened(i: &crate::harness::Importer, opened_on: &str) -> uuid::Uuid {
    use crate::entity_fixture::{certificate, cmd, corporation, port, workplace_from};
    let actor = crate::file_place::actor(i);
    let store = console_entity_adapter_postgres::PgEntityStore::new(i.f.rt.clone());
    let entity = store
        .create_entity(
            &cmd(&actor),
            corporation(crate::file_place::ENTITY, "000211-0006241"),
        )
        .await
        .unwrap()
        .record
        .id;
    let registration = store
        .create_registration(&cmd(&actor), entity, certificate("000-81-00009"))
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

/// During setup a workplace whose 개설일 nobody entered (the add sheet sent the day it was
/// saved) has no known opening: the import places people from their hire date with no note,
/// and the workplace then opens with its earliest placement. A rollback takes that back.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn during_setup_a_workplace_saved_without_its_opening_date_places_from_the_hire_date(
    pool: PgPool,
) {
    let i = importer(pool).await;
    let saved = today(&i).await;
    let workplace = workplace_opened(&i, &saved).await;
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
    let solo = console_hr_adapter_postgres::corrections::SecondPersonContext {
        other_eligible_holders: 0,
        sole_holder_refuse: false,
        routed: false,
    };
    (i.f.hr.rollback_import(principal, run, body, None, solo))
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

/// During setup a 개설일 a person entered still holds: a person hired before it is noted, and
/// placed from the opening.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn during_setup_an_entered_later_opening_date_is_noted_and_starts_the_placement(
    pool: PgPool,
) {
    let i = importer(pool).await;
    let workplace = workplace_opened(&i, "2025-03-04").await;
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
    let workplace = workplace_opened(&i, &saved).await;
    i.operating().await;
    let (run, notes, digest) = hired_2024(&i, workplace).await;
    assert_eq!(notes, [(Some(2), Some(saved.clone()))]);
    i.apply(run, &digest).await.unwrap();
    assert_eq!(
        placed_and_opened(&i, workplace).await,
        (saved.clone(), saved)
    );
}
