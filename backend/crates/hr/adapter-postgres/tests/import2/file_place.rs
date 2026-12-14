//! A roster that names its entity and workplace once, above the header (a
//! label and, further right, its value). The whole file is held until that
//! entity and workplace are set up and the entity confirmed once; the same
//! run then continues without a new upload. Departments are matched in that
//! workplace only; one it does not have is listed to create there.

use console_entity_adapter_postgres::PgEntityStore;
use console_entity_application::Actor;
use console_hr_adapter_postgres::import::types::{
    EmployeeImportApplyRequest, EmployeeImportDryRunSummary,
};
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::grid::GridSheet;
use console_hr_domain::import::plan::Decisions;
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, grid, importer};

use crate::entity_fixture;

/// A corporation's name is written in Hangul, or the entity is not offered as an employer.
const ENTITY: &str = entity_fixture::ENTITY_NAME;
const SITE: &str = "Synthetic Site";
const TEAM: &str = "Synthetic Team";
const NEW_TEAM: &str = "Synthetic New Team";

/// The label block, a header on the fourth row, and three people: one in a
/// department the workplace has, one with none, one in a department to create.
fn roster(entity: &str, site: &str) -> GridSheet {
    let mut cells = vec![(0, 0, "Company name"), (1, 0, "Workplace")];
    if !entity.is_empty() {
        cells.push((0, 3, entity));
    }
    if !site.is_empty() {
        cells.push((1, 3, site));
    }
    cells.extend([
        (3, 0, "Department"),
        (3, 1, "Employee Name"),
        (3, 2, "Hire Date"),
        (4, 0, TEAM),
        (4, 1, "Avery Stone"),
        (4, 2, "2024-03-04"),
        (5, 1, "Blair Hart"),
        (5, 2, "2023-01-02"),
        (6, 0, NEW_TEAM),
        (6, 1, "Casey Moore"),
        (6, 2, "2022-05-06"),
    ]);
    grid("Roster", &cells)
}

fn actor(i: &Importer) -> Actor {
    Actor {
        org: i.f.principal.org_id,
        user: i.f.principal.user_id,
        trace: console_kernel_core::TraceContext::generate(),
        command_id: None,
        scope: console_entity_application::EntityScope::Tenant,
    }
}

/// The entity, certified, with one workplace named `site`; `(workplace, store)`.
async fn set_up(i: &Importer, site: &str) -> (Uuid, PgEntityStore) {
    let actor = actor(i);
    let store = PgEntityStore::new(i.f.rt.clone());
    let cmd = || entity_fixture::cmd(&actor);
    let entity = store
        .create_entity(
            &cmd(),
            entity_fixture::corporation(ENTITY, "000211-0006241"),
        )
        .await
        .unwrap()
        .record
        .id;
    let registration = store
        .create_registration(&cmd(), entity, entity_fixture::certificate("000-81-00009"))
        .await
        .unwrap()
        .record
        .id;
    let workplace = store
        .create_workplace(
            &cmd(),
            entity,
            entity_fixture::workplace_from(registration, site),
            entity_fixture::port(),
        )
        .await
        .unwrap()
        .record
        .id;
    (workplace, store)
}

async fn department(i: &Importer, store: &PgEntityStore, name: &str, workplace: Uuid) -> Uuid {
    store
        .apply_org_setup_batch(
            &entity_fixture::cmd(&actor(i)),
            vec![entity_fixture::under_workplace("d", name, workplace)],
            entity_fixture::port(),
        )
        .await
        .unwrap()
        .units[0]
        .org_unit_id
}

fn reasons(plan: &EmployeeImportDryRunSummary) -> Vec<(&'static str, bool, Option<i32>)> {
    let mut found: Vec<_> = plan
        .review
        .items
        .iter()
        .filter(|i| i.reason != "employee_number_missing")
        .map(|i| (i.reason, i.blocking, i.row))
        .collect();
    found.sort_unstable();
    found
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_file_waits_for_its_entity_and_the_same_run_continues_once_it_is_set_up(pool: PgPool) {
    let i = importer(pool).await;
    let run = i
        .preview(
            "labelled.xlsx",
            &[roster(ENTITY, SITE)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let held = i.dry_run(run, Decisions::default()).await;
    assert_eq!(
        reasons(&held)
            .into_iter()
            .filter(|r| r.1)
            .collect::<Vec<_>>(),
        [("file_company_unknown", true, None)]
    );
    let unknown = held
        .review
        .items
        .iter()
        .find(|i| i.reason == "file_company_unknown")
        .unwrap();
    assert_eq!(
        (
            unknown.cell.as_deref(),
            unknown.value.as_deref(),
            unknown.rows
        ),
        (Some("D1"), Some(ENTITY), 3)
    );
    let refused = i.apply(run, &held.dry_run_digest).await.unwrap_err();
    assert_eq!(refused.code, "import_unresolved");

    let (site, store) = set_up(&i, SITE).await;
    let team = department(&i, &store, TEAM, site).await;
    let asked = i.dry_run(run, Decisions::default()).await;
    let company = asked
        .review
        .items
        .iter()
        .find(|i| i.reason == "company_unconfirmed")
        .unwrap_or_else(|| panic!("{:?}", asked.review.items));
    assert_eq!(
        (company.blocking, company.row, company.rows),
        (true, None, 3)
    );
    assert_eq!(
        asked
            .review
            .items
            .iter()
            .filter(|i| i.reason == "company_unconfirmed")
            .count(),
        1,
        "one answer for the whole file"
    );
    let mut decisions = Decisions::default();
    decisions.company_map.insert(
        company.resolution.as_ref().unwrap().key.clone(),
        Some(company.candidates[0].id),
    );
    let placed = i.dry_run(run, decisions.clone()).await;
    assert_eq!(placed.review.blocking, 0, "{:?}", placed.review.items);
    let to_create = placed
        .review
        .items
        .iter()
        .find(|i| i.reason == "unit_to_create")
        .unwrap();
    assert_eq!(
        (
            to_create.value.as_deref(),
            to_create.workplace_id,
            to_create.rows
        ),
        (Some(NEW_TEAM), Some(site), 1)
    );
    let place = |name: &str| {
        let row = placed.rows.iter().find(|r| r.name == name).unwrap();
        let person = row.new_person.as_ref().unwrap();
        (person.workplace_id, person.org_unit_id)
    };
    assert_eq!(place("Avery Stone"), (Some(site), Some(team)));
    assert_eq!(place("Blair Hart"), (Some(site), None));
    assert_eq!(place("Casey Moore"), (Some(site), None));

    // Brought in without a department instead: no longer one to create, still at the workplace.
    let mut without = decisions.clone();
    without
        .unit_map
        .insert(to_create.resolution.as_ref().unwrap().key.clone(), None);
    let unplaced = i.dry_run(run, without).await;
    assert_eq!(unplaced.review.blocking, 0, "{:?}", unplaced.review.items);
    assert!(
        unplaced
            .review
            .items
            .iter()
            .all(|i| i.reason != "unit_to_create")
    );
    let casey = unplaced
        .rows
        .iter()
        .find(|r| r.name == "Casey Moore")
        .unwrap()
        .new_person
        .as_ref()
        .unwrap();
    assert_eq!(
        (casey.workplace_id, casey.org_unit_id, casey.unplaced_reason),
        (Some(site), None, Some("unit_left_unplaced"))
    );

    // The person confirms the list and the department is created; the next check places them.
    let new_team = department(&i, &store, NEW_TEAM, site).await;
    let ready = i.dry_run(run, decisions).await;
    assert!(
        ready
            .review
            .items
            .iter()
            .all(|i| i.reason != "unit_to_create")
    );
    assert_eq!(
        ready
            .rows
            .iter()
            .find(|r| r.name == "Casey Moore")
            .unwrap()
            .new_person
            .as_ref()
            .unwrap()
            .org_unit_id,
        Some(new_team)
    );
    i.apply(run, &ready.dry_run_digest).await.unwrap();
    assert_eq!(
        i.count("SELECT count(*) FROM employment_assignments WHERE org_id = $1 AND superseded_at IS NULL")
            .await,
        3
    );
}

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
    let report =
        i.f.hr
            .apply_import(
                i.f.principal.clone(),
                i.store.clone(),
                run,
                EmployeeImportApplyRequest {
                    dry_run_digest: plan.dry_run_digest.clone(),
                    skip_unresolved: true,
                },
            )
            .await
            .unwrap();
    assert_eq!(report.inserted, 2);
    assert_eq!(
        i.count("SELECT count(*) FROM employees WHERE org_id = $1")
            .await,
        2
    );
}
