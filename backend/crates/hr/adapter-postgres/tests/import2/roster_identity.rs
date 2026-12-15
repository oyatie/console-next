// SPDX-License-Identifier: LicenseRef-Proprietary
//! A person is a name and a registration number: a re-import of the same file
//! finds everyone again and asks nothing; a row without a number is refused
//! with a code a person fixes in place; a row without a hire date comes in
//! flagged, bound to its department and placed; a run whose numbers could
//! not be sealed is refused before it is planned. Every number here is made up.

use console_hr_adapter_postgres::import::cells_repair::ImportCellsRepairRequest;
use console_hr_adapter_postgres::import::sheet::SheetContext;
use console_hr_adapter_postgres::import::types::XlsxUpload;
use console_hr_adapter_postgres::import::workbook::parse_workbook;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::grid::GridSheet;
use sqlx::PgPool;

use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{decisions, importer, map, table};
use crate::shared;

// The catalog's own headers, the department and the workplace `setup_headquarters` opens.
const HEADERS: [&str; 5] = ["성명", "주민등록번호", "부서", "사업장", "입사일"];
const HR: &str = "인사팀";
const HQ: &str = "본사";

fn roster(rows: &[[&str; 4]]) -> Vec<GridSheet> {
    let mut lines: Vec<&[&str]> = vec![&HEADERS[..4]];
    lines.extend(rows.iter().map(<[&str; 4]>::as_slice));
    vec![table("Roster", 0, &lines)]
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_same_file_twice_finds_everyone_and_asks_nothing(pool: PgPool) {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    i.unit(HR).await;
    let (a, b, c) = (synthetic_rrn("a"), synthetic_rrn("b"), synthetic_rrn("c"));
    // Two people of one name told apart by their numbers; nobody has an employee number.
    let file = roster(&[
        ["Test One", &a, HR, HQ],
        ["Hong Gildong", &b, HR, HQ],
        ["Hong Gildong", &c, HR, HQ],
    ]);
    let first = i.load("roster.xlsx", &file, decisions()).await;
    assert_eq!(first.inserted, 3);
    let run = i
        .preview("roster.xlsx", &file, &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let again = i.dry_run(run, decisions()).await;
    let outcomes: Vec<_> = again
        .rows
        .iter()
        .map(|r| (r.outcome, r.matched_by))
        .collect();
    assert_eq!(outcomes, [("unchanged", Some("rrn")); 3]);
    assert_eq!((again.review.blocking, again.insert_candidates), (0, 0));
    assert!(again.rows.iter().all(|r| r.candidates.is_empty()));
    // The dry run showed who each row is: its access record names everyone it matched.
    assert_eq!(i.count(&dry_run_subjects(run)).await, 3);
    let report = i.apply(run, &again.dry_run_digest).await.unwrap();
    assert_eq!((report.inserted, report.updated), (0, 0));
    let people = i
        .count("SELECT count(*) FROM employees WHERE org_id = $1")
        .await;
    let numbers = i
        .count("SELECT count(*) FROM employee_rrn WHERE org_id = $1")
        .await;
    let effects = i
        .count(&format!(
            "SELECT count(*) FROM import_run_effects WHERE org_id = $1 AND run_id = '{run}'"
        ))
        .await;
    assert_eq!(
        (people, numbers, effects),
        (3, 3, 0),
        "an applied re-import never duplicates and writes nothing"
    );
    // The numbers swapped between the namesakes: a mismatch for a person to settle, never a merge.
    let swapped = roster(&[["Hong Gildong", &c, HR, HQ], ["Test One", &b, HR, HQ]]);
    let run = i
        .preview("swapped.xlsx", &swapped, &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    assert_eq!(plan.rows[0].outcome, "unchanged");
    assert_eq!(
        (plan.rows[1].refusal_code, plan.rows[1].refusal_field),
        (Some("identity_mismatch"), Some("name"))
    );
    // The person matched and the candidate shown for the mismatch are both named.
    assert_eq!(i.count(&dry_run_subjects(run)).await, 2);
}

/// How many people on file the dry run of `run` names as subjects of its access record.
fn dry_run_subjects(run: uuid::Uuid) -> String {
    format!(
        "SELECT count(*) FROM employees e WHERE e.org_id = $1 AND EXISTS (SELECT 1 FROM audit_events a \
         WHERE a.org_id = $1 AND a.action = 'data_import.dry_run' AND a.target_id = '{run}' \
           AND a.after_snap->'subject_ids' ? e.id::text)"
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_new_person_without_a_registration_number_is_refused_and_fixed_in_place(pool: PgPool) {
    let mut i = importer(pool).await;
    i.add_identity = false;
    i.operating().await;
    let a = synthetic_rrn("kept");
    let file = roster(&[["Test One", &a, "", ""], ["Test Two", "", "", ""]]);
    let run = i
        .preview("roster.xlsx", &file, &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    assert_eq!(plan.rows[0].outcome, "insert");
    assert_eq!(
        (plan.rows[1].refusal_code, plan.rows[1].refusal_field),
        (Some("identity_number_required"), Some("rrn"))
    );
    assert!(
        plan.review.blocking > 0,
        "the refusal holds apply until answered"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_missing_hire_date_is_typed_in_place_without_a_column(pool: PgPool) {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    i.unit(HR).await;
    let file = roster(&[["Test One", &synthetic_rrn("undated"), HR, HQ]]);
    let run = i
        .preview("roster.xlsx", &file, &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    let person = plan.rows[0].new_person.as_ref().unwrap();
    assert_eq!(
        (plan.rows[0].outcome, person.hire_date.as_deref()),
        ("insert", None)
    );
    assert_eq!(person.data_health_flags, ["missing_hire_date"]);
    let flagged: Vec<_> = plan
        .review
        .items
        .iter()
        .map(|x| (x.reason, x.blocking))
        .collect();
    assert_eq!(flagged, [("missing_hire_date", false)]);
    // The hire date is typed in place even though the file has no hire date column.
    let key = plan.rows[0].source_key.clone();
    i.f.hr
        .repair_import_cells(
            i.f.principal.clone(),
            run,
            ImportCellsRepairRequest {
                cells: map(&[(key.as_str(), map(&[("hire_date", "2024-03-04".to_owned())]))]),
            },
        )
        .await
        .unwrap();
    let dated = i.dry_run(run, decisions()).await;
    let dated_person = dated.rows[0].new_person.as_ref().unwrap();
    assert_eq!(dated_person.hire_date.as_deref(), Some("2024-03-04"));
    assert!(dated_person.data_health_flags.is_empty());
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_without_a_hire_date_comes_in_bound_placed_and_still_open_to_a_date(pool: PgPool) {
    let i = importer(pool).await;
    let (_, workplace) = shared::setup_headquarters(&i, i.f.branch).await;
    let unit = i.unit(HR).await;
    let rrn = synthetic_rrn("undated");
    i.load(
        "roster.xlsx",
        &roster(&[["Test One", &rrn, HR, HQ]]),
        decisions(),
    )
    .await;
    let (id, _, status) = i.person("Test One").await;
    let (hire, bound): (Option<time::Date>, Option<uuid::Uuid>) =
        sqlx::query_as("SELECT hire_on, org_unit_id FROM employees WHERE id = $1")
            .bind(id)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    assert_eq!((status.as_str(), hire, bound), ("ACTIVE", None, Some(unit)));
    let placed: Option<uuid::Uuid> = sqlx::query_scalar(
        "SELECT workplace_id FROM employment_resolved_assignments WHERE employee_id = $1",
    )
    .bind(id)
    .fetch_optional(&i.owner)
    .await
    .unwrap()
    .flatten();
    assert_eq!(placed, Some(workplace), "placed from the day of apply");
    // The file later gives the date: the person is found, and the date goes to a correction.
    let dated = vec![table(
        "Roster",
        0,
        &[&HEADERS, &["Test One", &rrn, HR, HQ, "2024-03-04"]],
    )];
    let run = i
        .preview("dated.xlsx", &dated, &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    assert_eq!(
        (plan.rows[0].employee_id, plan.review.blocking),
        (Some(id), 0)
    );
    let held: Vec<_> = plan.rows[0]
        .deferred
        .iter()
        .map(|d| (d.field, d.route))
        .collect();
    assert_eq!(held, [("hire_date", "correction")]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn numbers_that_could_not_be_sealed_refuse_the_dry_run(pool: PgPool) {
    let i = importer(pool).await;
    let file = roster(&[["Test One", &synthetic_rrn("sealed"), "", ""]]);
    let memory =
        i.f.hr
            .import_column_memory(i.f.principal.org_id)
            .await
            .unwrap();
    let mapping = crate::harness::confirmed(&file, &memory);
    // Without a vault the column is dropped at upload, and the sheet says so as a blocking note.
    let context = SheetContext {
        filename: "roster.xlsx",
        org: i.org(),
        vault: None,
    };
    let parsed = parse_workbook(&context, &file, &memory, &mapping).unwrap();
    assert!(
        parsed
            .notes
            .iter()
            .any(|n| n.reason == "rrn_unavailable" && n.blocking)
    );
    let upload = XlsxUpload {
        filename: "roster.xlsx".into(),
        bytes: Vec::new(),
        mapping: None,
        pay_period_start: None,
        pay_period_end: None,
    };
    let run =
        i.f.hr
            .preview_import(i.f.principal.clone(), upload, "c".repeat(64), parsed)
            .await
            .unwrap()
            .run_id;
    let refused = i.try_dry_run(run, decisions()).await.unwrap_err();
    assert_eq!(
        (refused.status.as_u16(), refused.code),
        (503, "import_rrn_unavailable")
    );
    assert_eq!(
        i.count("SELECT count(*) FROM employees WHERE org_id = $1")
            .await,
        0
    );
}
