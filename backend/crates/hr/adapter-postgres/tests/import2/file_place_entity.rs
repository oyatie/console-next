// SPDX-License-Identifier: LicenseRef-Proprietary
//! A roster whose label block names only its legal entity places people as a
//! roster with an entity column does; a roster whose label names the workplace
//! while a column names several entities asks about each entity.

use console_hr_adapter_postgres::import::types::EmployeeImportDryRunSummary;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::plan::Decisions;
use sqlx::PgPool;

use crate::file_place::{ENTITY, SITE, department, set_up};
use crate::harness::{grid, importer};

const TEAM: &str = "Synthetic Team";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_entity_labelled_alone_places_its_people_in_their_departments(pool: PgPool) {
    let i = importer(pool).await;
    let (site, store) = set_up(&i, SITE).await;
    let team = department(&i, &store, TEAM, site).await;
    let sheet = grid(
        "Roster",
        &[
            (0, 0, "Company name"),
            (0, 3, ENTITY),
            (2, 0, "Department"),
            (2, 1, "Employee Name"),
            (2, 2, "Hire Date"),
            (3, 0, TEAM),
            (3, 1, "Avery Stone"),
            (3, 2, "2024-03-04"),
        ],
    );
    let run = i
        .preview("entity.xlsx", &[sheet], &WorkbookMappingRequest::default())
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
    let placed = i.dry_run(run, decisions).await;
    assert_eq!(placed.review.blocking, 0, "{:?}", placed.review.items);
    let person = placed.rows[0].new_person.as_ref().unwrap();
    assert_eq!(
        (person.workplace_id, person.org_unit_id),
        (Some(site), Some(team))
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_labelled_workplace_with_an_entity_column_asks_about_each_entity(pool: PgPool) {
    let i = importer(pool).await;
    let (site, _) = set_up(&i, SITE).await;
    let other = "Synthetic Trading";
    let sheet = grid(
        "Roster",
        &[
            (0, 0, "Workplace"),
            (0, 3, SITE),
            (2, 0, "Company name"),
            (2, 1, "Employee Name"),
            (2, 2, "Hire Date"),
            (3, 0, ENTITY),
            (3, 1, "Avery Stone"),
            (3, 2, "2024-03-04"),
            (4, 0, other),
            (4, 1, "Blair Hart"),
            (4, 2, "2023-01-02"),
        ],
    );
    let run = i
        .preview("mixed.xlsx", &[sheet], &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let asked = i.dry_run(run, Decisions::default()).await;
    let mut entities: Vec<_> = asked
        .review
        .items
        .iter()
        .filter(|i| matches!(i.reason, "company_unconfirmed" | "file_company_unknown"))
        .map(|i| (i.row, i.value.as_deref().unwrap_or_default()))
        .collect();
    entities.sort_unstable();
    assert_eq!(
        entities,
        [(Some(4), ENTITY), (Some(5), other)],
        "{:?}",
        asked.review.items
    );

    // A workplace label no entity has still holds the whole file.
    let sheet = grid(
        "Roster",
        &[
            (0, 0, "Workplace"),
            (0, 3, "Unknown Site"),
            (2, 0, "Company name"),
            (2, 1, "Employee Name"),
            (3, 0, ENTITY),
            (3, 1, "Avery Stone"),
            (4, 0, other),
            (4, 1, "Blair Hart"),
        ],
    );
    let run = i
        .preview("unknown.xlsx", &[sheet], &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let held = i.dry_run(run, Decisions::default()).await;
    let holds = |plan: &EmployeeImportDryRunSummary| -> Vec<String> {
        plan.review
            .items
            .iter()
            .filter(|i| i.reason == "file_workplace_unknown" && i.row.is_none() && i.blocking)
            .map(|i| i.resolution.as_ref().unwrap().key.clone())
            .collect()
    };
    // One question per entity: an answer for one entity's people never places the other's.
    let keys = holds(&held);
    assert_eq!(keys.len(), 2, "{:?}", held.review.items);
    let mut answer = Decisions::default();
    answer.workplace_map.insert(keys[0].clone(), Some(site));
    let still = i.dry_run(run, answer).await;
    assert_eq!(holds(&still), keys[1..], "{:?}", still.review.items);
}

/// An entity-only label naming an entity not set up yet asks on each row without holding the
/// file; once the entity is set up, the same run offers it, and one answer places every row.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_entity_labelled_alone_is_offered_once_it_is_set_up(pool: PgPool) {
    let i = importer(pool).await;
    let sheet = grid(
        "Roster",
        &[
            (0, 0, "Company name"),
            (0, 3, ENTITY),
            (2, 0, "Employee Name"),
            (2, 1, "Hire Date"),
            (3, 0, "Avery Stone"),
            (3, 1, "2024-03-04"),
            (4, 0, "Blair Hart"),
            (4, 1, "2023-01-02"),
        ],
    );
    let run = i
        .preview("unset.xlsx", &[sheet], &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let asked = i.dry_run(run, Decisions::default()).await;
    let company: Vec<_> = asked
        .review
        .items
        .iter()
        .filter(|i| matches!(i.reason, "company_unconfirmed" | "file_company_unknown"))
        .map(|i| (i.reason, i.row, i.blocking, i.candidates.len()))
        .collect();
    assert_eq!(
        company,
        [("company_unconfirmed", Some(4), false, 0)],
        "{:?}",
        asked.review.items
    );
    assert_eq!(asked.review.blocking, 0, "{:?}", asked.review.items);

    let (site, _) = set_up(&i, SITE).await;
    let offered = i.dry_run(run, Decisions::default()).await;
    let items: Vec<_> = offered
        .review
        .items
        .iter()
        .filter(|i| i.reason == "company_unconfirmed")
        .collect();
    // One question for the label, covering both people.
    assert_eq!(
        (items.len(), items[0].rows),
        (1, 2),
        "{:?}",
        offered.review.items
    );
    assert!(
        items
            .iter()
            .all(|i| i.candidates.iter().any(|c| c.name == ENTITY)),
        "{items:?}"
    );
    let mut decisions = Decisions::default();
    decisions.company_map.insert(
        items[0].resolution.as_ref().unwrap().key.clone(),
        Some(items[0].candidates[0].id),
    );
    let placed = i.dry_run(run, decisions).await;
    assert!(
        !placed
            .review
            .items
            .iter()
            .any(|i| i.reason == "company_unconfirmed"),
        "{:?}",
        placed.review.items
    );
    assert!(
        placed
            .rows
            .iter()
            .all(|row| row.new_person.as_ref().unwrap().workplace_id == Some(site)),
        "{:?}",
        placed.rows
    );
}
