// SPDX-License-Identifier: LicenseRef-Proprietary
//! A labelled roster whose label block names no workplace, or one the
//! confirmed entity does not have, is held with the cell to fix; one or two
//! bad rows are held while the rest of the file applies.

use console_hr_adapter_postgres::import::types::EmployeeImportApplyRequest;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::plan::Decisions;
use sqlx::PgPool;

use crate::file_place::{ENTITY, SITE, roster, set_up};
use crate::harness::{grid, importer};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_blank_or_unknown_workplace_holds_the_file_with_its_cell(pool: PgPool) {
    let i = importer(pool).await;
    let blank = i
        .preview(
            "blank.xlsx",
            &[roster(ENTITY, "")],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let held = i.dry_run(blank, Decisions::default()).await;
    let missing = held
        .review
        .items
        .iter()
        .find(|i| i.reason == "file_workplace_missing")
        .unwrap();
    assert_eq!(
        (missing.blocking, missing.row, missing.cell.as_deref()),
        (true, None, Some("A2"))
    );

    set_up(&i, "Another Site").await;
    // After go-live: during setup the certified entity binds and the workplace is created.
    i.operating().await;
    let run = i
        .preview(
            "labelled.xlsx",
            &[roster(ENTITY, SITE)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let asked = i.dry_run(run, Decisions::default()).await;
    let company = asked
        .review
        .items
        .iter()
        .find(|i| i.reason == "company_unconfirmed")
        .unwrap_or_else(|| panic!("{:?}", asked.review.items));
    let mut decisions = Decisions::default();
    decisions.company_map.insert(
        company.resolution.as_ref().unwrap().key.clone(),
        Some(company.candidates[0].id),
    );
    let held = i.dry_run(run, decisions).await;
    let unknown = held
        .review
        .items
        .iter()
        .find(|i| i.reason == "file_workplace_unknown")
        .unwrap();
    assert_eq!(
        (
            unknown.blocking,
            unknown.row,
            unknown.cell.as_deref(),
            unknown.value.as_deref()
        ),
        (true, None, Some("D2"), Some(SITE))
    );
    assert_eq!(
        i.apply(run, &held.dry_run_digest).await.unwrap_err().code,
        "import_unresolved"
    );
}

/// An entity label that resembles no entity still lets the importer pick, in
/// this run, the entity it means; the file is then placed at its workplace.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_unknown_entity_label_is_answered_with_the_entity_it_means(pool: PgPool) {
    let i = importer(pool).await;
    let (site, _) = set_up(&i, SITE).await;
    // After go-live: during setup an entity the console lacks is created, not asked about.
    i.operating().await;
    let run = i
        .preview(
            "labelled.xlsx",
            &[roster("Synthetic Unrelated Holdings", SITE)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let held = i.dry_run(run, Decisions::default()).await;
    let unknown = held
        .review
        .items
        .iter()
        .find(|i| i.reason == "file_company_unknown")
        .unwrap_or_else(|| panic!("{:?}", held.review.items));
    assert!(unknown.candidates.is_empty());
    let resolution = unknown
        .resolution
        .as_ref()
        .expect("the entity is picked in this run");
    assert_eq!(resolution.decision, "company_map");
    let mut decisions = Decisions::default();
    decisions
        .company_map
        .insert(resolution.key.clone(), Some(site));
    let placed = i.dry_run(run, decisions).await;
    assert_eq!(placed.review.blocking, 0, "{:?}", placed.review.items);
    let blair = placed
        .rows
        .iter()
        .find(|r| r.name == "Blair Hart")
        .unwrap()
        .new_person
        .as_ref()
        .unwrap();
    assert_eq!(blair.workplace_id, Some(site));
    i.apply(run, &placed.dry_run_digest).await.unwrap();
    assert_eq!(
        i.count("SELECT count(*) FROM employees WHERE org_id = $1")
            .await,
        3
    );
    // The pick is remembered for the label, and nothing else is.
    assert_eq!(
        i.count("SELECT count(*) FROM import_value_memory WHERE org_id = $1")
            .await,
        1
    );
    assert_eq!(
        i.count("SELECT count(*) FROM import_value_memory WHERE org_id = $1 AND field = 'company'")
            .await,
        1
    );
}

/// One or two bad rows are held for remediation and the rest of the file applies.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn bad_rows_are_held_and_the_rest_apply(pool: PgPool) {
    let i = importer(pool).await;
    let sheet = grid(
        "Roster",
        &[
            (0, 0, "Employee Name"),
            (0, 1, "Hire Date"),
            (1, 0, "Avery Stone"),
            (1, 1, "2024-03-04"),
            (2, 0, "Blair Hart"),
            (2, 1, "not a date"),
            (3, 0, "Casey Moore"),
            (3, 1, "2022-05-06"),
            (4, 0, "Drew Lane"),
            (4, 1, "2021-13-40"),
        ],
    );
    let run = i
        .preview("rows.xlsx", &[sheet], &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, Decisions::default()).await;
    let outcomes: Vec<_> = plan
        .rows
        .iter()
        .map(|r| (r.name.as_str(), r.outcome, r.refusal_field))
        .collect();
    assert_eq!(
        outcomes,
        [
            ("Avery Stone", "insert", None),
            ("Blair Hart", "refused", Some("hire_date")),
            ("Casey Moore", "insert", None),
            ("Drew Lane", "refused", Some("hire_date")),
        ]
    );
    let report = crate::harness::with_driver_slot(i.f.hr.apply_import(
        i.f.principal.clone(),
        i.store.clone(),
        run,
        EmployeeImportApplyRequest {
            dry_run_digest: plan.dry_run_digest.clone(),
            skip_unresolved: true,
        },
    ))
    .await
    .unwrap();
    assert_eq!(report.inserted, 2);
    assert_eq!(
        i.count("SELECT count(*) FROM employees WHERE org_id = $1")
            .await,
        2
    );
}
