// SPDX-License-Identifier: LicenseRef-Proprietary
//! A row of the file without a name, and a personal email that does not read, are said on the
//! check, in the result and in the import list. The check also counts the leave numbers of people
//! on file, which the apply leaves out. People and numbers are synthetic.

use console_hr_domain::import::detect::WorkbookMappingRequest;
use sqlx::PgPool;

use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{decisions, importer, table};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_row_without_a_name_stands_in_the_check_the_result_and_the_import_list(pool: PgPool) {
    let mut i = importer(pool).await;
    i.add_identity = false;
    let rrns = [synthetic_rrn("Named One"), synthetic_rrn("nobody")];
    let header = [
        "name",
        "rrn",
        "employee_number",
        "hire_date",
        "employment_type",
        "personal_email",
    ];
    let named = [
        "Named One",
        &rrns[0],
        "S-1",
        "2024-03-04",
        "REGULAR",
        "not an address",
    ];
    let nameless = ["", &rrns[1], "S-2", "2024-03-04", "REGULAR", ""];
    let sheet = table("People", 0, &[&header, &named, &nameless]);
    let run = i
        .preview("staff.xlsx", &[sheet], &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    let mut said: Vec<_> = (plan.review.items.iter())
        .map(|item| (item.reason, item.blocking, item.cell.as_deref()))
        .collect();
    said.sort_unstable();
    let left_out = |rows: &[console_hr_adapter_postgres::import::types::SkippedImportRow]| {
        rows.iter()
            .map(|r| {
                (
                    (r.sheet.clone(), r.row, r.source_key.clone()),
                    r.employee_number.clone(),
                    (r.outcome.clone(), r.reason_code.clone()),
                )
            })
            .collect::<Vec<_>>()
    };
    let row = vec![(
        (
            "People".to_owned(),
            3,
            "filename:staff.xlsx|sheet:People|row:3".to_owned(),
        ),
        Some("S-2".to_owned()),
        ("refused".to_owned(), Some("name_missing".to_owned())),
    )];
    let report = i.apply(run, &plan.dry_run_digest).await.unwrap();
    let kept = i.f.hr.import_run(i.f.principal.clone(), run).await.unwrap();
    let kept = kept.apply_summary.unwrap();
    // Together, so that every place that loses the row is seen at once.
    assert_eq!(
        (
            said,
            left_out(&plan.nameless_rows),
            left_out(&report.skipped_rows),
            (report.input_rows, report.inserted, report.skipped),
            (&kept["input_rows"], &kept["inserted"], &kept["skipped"]),
        ),
        (
            vec![
                ("fact_invalid", false, Some("F2")),
                ("name_missing", false, Some("A3")),
            ],
            row.clone(),
            row,
            (2, 1, 1),
            (&2.into(), &1.into(), &1.into()),
        )
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn leave_numbers_of_people_on_file_are_counted_because_only_new_people_get_them(
    pool: PgPool,
) {
    let mut i = importer(pool).await;
    i.add_identity = false;
    let rrns = ["Kept One", "New One"].map(synthetic_rrn);
    let head = [
        "name",
        "rrn",
        "employee_number",
        "hire_date",
        "employment_type",
        "leave_remaining",
    ];
    let kept = ["Kept One", &rrns[0], "S-1", "2024-03-04", "REGULAR", "5"];
    let new = ["New One", &rrns[1], "S-2", "2024-03-04", "REGULAR", "7"];
    let mut counted = Vec::new();
    for rows in [&[&head[..], &kept][..], &[&head[..], &kept, &new][..]] {
        let sheet = table("People", 0, rows);
        let run = i
            .preview("staff.xlsx", &[sheet], &WorkbookMappingRequest::default())
            .await
            .unwrap()
            .run_id;
        let plan = i.dry_run(run, decisions()).await;
        counted.push((plan.insert_candidates, plan.leave_unstored_rows));
        i.apply(run, &plan.dry_run_digest).await.unwrap();
    }
    assert_eq!(counted, [(1, 0), (1, 1)]);
}
