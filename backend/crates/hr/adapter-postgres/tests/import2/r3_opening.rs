// SPDX-License-Identifier: LicenseRef-Proprietary
//! The opening-date review: a person placed at a workplace before the day it
//! opens is asked about at the dry run, and the placement starts on the
//! opening day.

use console_hr_domain::import::detect::WorkbookMappingRequest;
use sqlx::PgPool;

use crate::harness::{decisions, importer, table};
use crate::r3_import::headquarters;

/// The headers of the opening-date reviews' rosters.
pub(crate) const OPENING_HEADERS: [&str; 5] = ["사번", "성명", "입사일", "고용형태", "사업장"];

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
