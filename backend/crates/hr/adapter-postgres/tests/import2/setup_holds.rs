// SPDX-License-Identifier: LicenseRef-Proprietary
//! Before go-live nothing a person can fill in later keeps the apply closed: an employment
//! type nobody mapped comes in blank and flagged, a leave without its start or type comes in
//! on leave from today, flagged, and a row without a valid registration number is held while
//! the rest apply, with no skip to ask for. After go-live the same file is asked first. A
//! legal entity name is asked once, whatever the phase. People and numbers are synthetic.

use console_hr_domain::import::detect::WorkbookMappingRequest;
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{Importer, decisions, importer, table};

const HEADER: [&str; 8] = [
    "name",
    "rrn",
    "employee_number",
    "hire_date",
    "employment_type",
    "employment_status",
    "leave_type",
    "leave_start_date",
];

/// `(name, number, employment type, status)`; a number starting `BAD` gets a registration
/// number that does not read.
pub async fn staged(i: &Importer, people: &[[&str; 4]]) -> Uuid {
    let rows: Vec<Vec<String>> = (people.iter())
        .map(|[name, number, kind, status]| {
            let rrn = if number.starts_with("BAD") {
                "900101-12".to_owned()
            } else {
                synthetic_rrn(number)
            };
            [
                *name,
                rrn.as_str(),
                *number,
                "2024-03-04",
                *kind,
                *status,
                "",
                "",
            ]
            .map(str::to_owned)
            .to_vec()
        })
        .collect();
    let cells: Vec<Vec<&str>> = std::iter::once(HEADER.to_vec())
        .chain(rows.iter().map(|r| r.iter().map(String::as_str).collect()))
        .collect();
    let sheet: Vec<&[&str]> = cells.iter().map(Vec::as_slice).collect();
    (i.preview(
        "setup.xlsx",
        &[table("People", 0, &sheet)],
        &WorkbookMappingRequest::default(),
    )
    .await)
        .unwrap()
        .run_id
}

const FILE: [[&str; 4]; 4] = [
    ["Synthetic One", "S-1", "Special Contract", ""],
    ["Synthetic Two", "S-2", "REGULAR", "ON_LEAVE"],
    ["Synthetic Three", "BAD-3", "REGULAR", ""],
    ["Synthetic Four", "S-4", "REGULAR", ""],
];

async fn flag(i: &Importer, name: &str, key: &str) -> bool {
    sqlx::query_scalar(
        "SELECT coalesce((source_metadata ->> $3)::BOOLEAN, false) FROM employees \
         WHERE org_id = $1 AND name = $2",
    )
    .bind(i.org())
    .bind(name)
    .bind(key)
    .fetch_one(&i.owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_the_apply_takes_what_is_settled_and_flags_or_holds_the_rest(pool: PgPool) {
    let mut i = importer(pool).await;
    i.add_identity = false;
    let run = staged(&i, &FILE).await;
    let plan = i.dry_run(run, decisions()).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    let mut asked: Vec<_> = (plan.review.items.iter())
        .filter(|item| item.reason != "employee_number_missing")
        .map(|item| (item.reason, item.row))
        .collect();
    asked.sort_unstable();
    assert_eq!(
        asked,
        [
            ("employment_type_unmapped", Some(2)),
            ("leave_start_missing", Some(3)),
            ("leave_type_missing", Some(3)),
            // A number that is there but malformed is named as such, once, never as missing.
            ("rrn_invalid", Some(4)),
        ]
    );
    let report = i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(report.inserted, 3);
    let held: Vec<_> = (report.skipped_rows.iter())
        .map(|r| (r.row, r.reason_code.as_deref(), r.refusal_field.as_deref()))
        .collect();
    assert_eq!(held, [(4, Some("rrn_invalid"), Some("rrn"))]);
    let kind: Option<String> = sqlx::query_scalar(
        "SELECT p.employment_type FROM employees e \
         LEFT JOIN employee_employment_profiles p ON p.employee_id = e.id \
         WHERE e.org_id = $1 AND e.name = 'Synthetic One'",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    assert_eq!(kind, None);
    assert!(flag(&i, "Synthetic One", "employment_type_unmapped").await);
    let on_leave = i
        .count(
            "SELECT count(*) FROM employee_lifecycle_events l JOIN employees e ON e.id = l.employee_id \
             WHERE l.org_id = $1 AND e.name = 'Synthetic Two' AND l.event_type = 'LEAVE_OF_ABSENCE' \
               AND l.leave_type = 'OTHER' AND l.state = 'APPLIED'",
        )
        .await;
    assert_eq!(on_leave, 1);
    assert!(flag(&i, "Synthetic Two", "leave_start_missing").await);
    assert!(flag(&i, "Synthetic Two", "leave_type_missing").await);
    assert_eq!(
        i.count("SELECT count(*) FROM employees WHERE org_id = $1 AND name = 'Synthetic Three'")
            .await,
        0,
        "the held row is not written"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_the_same_file_is_asked_first_and_nothing_is_written(pool: PgPool) {
    let mut i = importer(pool).await;
    i.add_identity = false;
    i.operating().await;
    let run = staged(&i, &FILE).await;
    let plan = i.dry_run(run, decisions()).await;
    let refusals: Vec<_> = (plan.rows.iter()).map(|r| r.refusal_code).collect();
    assert_eq!(
        refusals,
        [
            None,
            Some("leave_start_required"),
            Some("rrn_invalid"),
            None
        ]
    );
    assert!(plan.review.blocking > 0);
    let refused = i.apply(run, &plan.dry_run_digest).await.unwrap_err();
    assert_eq!(
        (refused.status.as_u16(), refused.code),
        (422, "import_unresolved")
    );
    assert_eq!(
        i.count("SELECT count(*) FROM employees WHERE org_id = $1")
            .await,
        0
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_file_whose_every_row_is_held_is_asked_first(pool: PgPool) {
    let mut i = importer(pool).await;
    i.add_identity = false;
    let run = staged(&i, &[FILE[2]]).await;
    let plan = i.dry_run(run, decisions()).await;
    // Nothing would apply, so the apply stays closed with the question open.
    assert!(plan.review.blocking > 0, "{:?}", plan.review.items);
    let refused = i.apply(run, &plan.dry_run_digest).await.unwrap_err();
    assert_eq!(
        (refused.status.as_u16(), refused.code),
        (422, "import_unresolved")
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_legal_entity_name_is_asked_once_for_all_its_people(pool: PgPool) {
    let i = importer(pool).await;
    // After go-live: during setup each name the console lacks is created, not asked about.
    i.operating().await;
    let header: &[&str] = &["name", "hire_date", "company"];
    let mut rows = vec![header];
    let people: Vec<[String; 3]> = (1..=5)
        .map(|n| {
            let company = if n <= 3 {
                "Synthetic One Co"
            } else {
                "Synthetic Two Co"
            };
            [
                format!("Synthetic Person {n}"),
                "2024-03-04".to_owned(),
                company.to_owned(),
            ]
        })
        .collect();
    let cells: Vec<Vec<&str>> = (people.iter())
        .map(|p| p.iter().map(String::as_str).collect())
        .collect();
    rows.extend(cells.iter().map(Vec::as_slice));
    let run = (i
        .preview(
            "entities.xlsx",
            &[table("People", 0, &rows)],
            &WorkbookMappingRequest::default(),
        )
        .await)
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    let asked: Vec<_> = (plan.review.items.iter())
        .filter(|item| item.reason == "company_unconfirmed")
        .map(|item| (item.value.as_deref().unwrap(), item.rows))
        .collect();
    assert_eq!(asked, [("Synthetic One Co", 3), ("Synthetic Two Co", 2)]);
}

/// The setup entry code: what a row left out during setup records, no reason asked.
fn left_out(key: &str) -> console_hr_domain::import::plan::Decisions {
    let mut d = decisions();
    d.exclusions.insert(
        key.to_owned(),
        console_hr_domain::import::plan::Exclusion {
            reason_code: "SETUP_ENTRY".into(),
            note: None,
        },
    );
    d
}

/// During setup a held row is left out with no reason asked: the client sends the setup entry
/// code, the row is excluded and the rest apply.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn during_setup_a_row_is_left_out_without_a_reason(pool: PgPool) {
    let mut i = importer(pool).await;
    i.add_identity = false;
    let run = staged(&i, &FILE).await;
    let held = i.dry_run(run, decisions()).await;
    let plan = i.dry_run(run, left_out(&held.rows[2].source_key)).await;
    assert_eq!(plan.rows[2].outcome, "excluded");
    assert_eq!(plan.excluded_rows, 1);
    let report = i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(report.inserted, 3);
    assert_eq!(
        i.count("SELECT count(*) FROM employees WHERE org_id = $1 AND name = 'Synthetic Three'")
            .await,
        0,
        "the row left out is not written"
    );
}

/// After go-live the setup entry code is no reason to leave a row out.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_row_left_out_needs_a_reason(pool: PgPool) {
    let mut i = importer(pool).await;
    i.add_identity = false;
    i.operating().await;
    let run = staged(&i, &FILE).await;
    let held = i.dry_run(run, decisions()).await;
    let refused = (i.try_dry_run(run, left_out(&held.rows[2].source_key)).await).unwrap_err();
    assert_eq!(refused.status.as_u16(), 422, "{refused:?}");
}

/// A dry run made in setup, with a row left out by the setup code, and applied once the tenant
/// operates: the setup code is no reason any more, so the apply asks for a new dry run and writes
/// nothing.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_dry_run_with_a_row_left_out_is_not_applied_after_go_live(pool: PgPool) {
    let mut i = importer(pool).await;
    i.add_identity = false;
    let run = staged(&i, &FILE).await;
    let held = i.dry_run(run, decisions()).await;
    let plan = i.dry_run(run, left_out(&held.rows[2].source_key)).await;
    i.operating().await;
    let refused = i.apply(run, &plan.dry_run_digest).await.unwrap_err();
    assert_eq!(
        (refused.status.as_u16(), refused.code),
        (409, "dry_run_from_setup"),
        "{refused:?}"
    );
    assert_eq!(
        i.count("SELECT count(*) FROM employees WHERE org_id = $1")
            .await,
        0,
        "nothing is written"
    );
}
