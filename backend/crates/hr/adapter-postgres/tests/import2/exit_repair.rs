// SPDX-License-Identifier: LicenseRef-Proprietary
//! An answer in the review means what the same text in the file would, "still works here" is one of
//! them, and no date of a row is dropped without a word.
#![allow(clippy::unwrap_used)]

use console_hr_adapter_postgres::import::cells_repair::ImportCellsRepairRequest;
use console_hr_domain::import::detect::{SheetMappingRequest, WorkbookMappingRequest};
use console_hr_domain::import::exit_day::ExitDay;
use sqlx::PgPool;

use crate::harness::synthetic_identity::{HEADER, synthetic_rrn};
use crate::harness::{decisions, importer, map, table};

const LEFT: &str = "termination date";
const OWN: &str = "Last working day";
const INSURED: &str = "Insurance ended";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_held_person_leaves_or_works_here_as_each_cell_is_answered(pool: PgPool) {
    let i = importer(pool).await;
    let people = [
        ["Synthetic A soon", "soon", "", ""],
        ["Synthetic B differ", "2026-03-31", "2026-02-28", ""],
        ["Synthetic C left", "2026-03-01", "", "2026-03-31"],
        ["Synthetic D gone", "", "", "2027-01-01"],
        ["Synthetic E here", "9999-12-31", "", ""],
        ["Synthetic F here", "9999-12-31", "", ""],
    ];
    let numbers = people.map(|person| synthetic_rrn(person[0]));
    let mut rows = vec![vec!["name", "hire_date", LEFT, OWN, INSURED, HEADER]];
    for ([name, left, own, insured], number) in people.iter().zip(&numbers) {
        rows.push(vec![name, "2024-01-02", left, own, insured, number]);
    }
    let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    let target = |target: &str| Some(target.to_owned());
    let sheet = SheetMappingRequest {
        header_row: Some(1),
        columns: map(&[
            ("A", target("name")),
            ("B", target("hire_date")),
            ("C", target("exit_date")),
            ("D", target("exit_date")),
            ("E", target("exit_date")),
            ("F", target("rrn")),
        ]),
        exit_day: map(&[("C", ExitDay::DayAfter), ("E", ExitDay::NotExit)]),
        ..Default::default()
    };
    let mapping = WorkbookMappingRequest {
        sheets: map(&[("People", sheet)]),
    };
    let file = [table("People", 0, &rows)];
    let run = i.preview("a.xlsx", &file, &mapping).await.unwrap().run_id;
    let plan = i.dry_run(run, decisions()).await;
    let asked: Vec<_> = (plan.review.items.iter())
        .filter(|item| item.field == Some("exit_date") && item.resolution.is_some())
        .map(|item| (item.reason, item.cell.as_deref(), item.value.as_deref()))
        .collect();
    let both = "termination date 2026-03-31, Last working day 2026-02-28";
    assert_eq!(
        asked,
        [
            ("invalid_date", Some("C2"), None),
            ("exit_dates_differ", Some("C3"), Some(both)),
            ("invalid_date", Some("C6"), None),
            ("invalid_date", Some("C7"), None),
        ]
    );
    let answer = async |answers: &[(usize, &str, &str)]| {
        let cells = (answers.iter())
            .map(|(row, field, text)| {
                let fix = map(&[(*field, (*text).to_owned())]);
                (plan.rows[*row].source_key.clone(), fix)
            })
            .collect();
        let request = ImportCellsRepairRequest { cells };
        let caller = i.f.principal.clone();
        i.f.hr.repair_import_cells(caller, run, request).await
    };
    // Only a cell that the row has takes an answer, and only a date or "not an exit".
    for (field, text) in [
        ("exit_date:D", "not_exit"),
        ("exit_date:C", "still here"),
        ("hire_date", "not_exit"),
    ] {
        assert!(answer(&[(0, field, text)]).await.is_err(), "{field} {text}");
    }
    answer(&[
        (0, "exit_date:C", "2026-03-01"),
        (1, "exit_date:C", "2026-03-31"),
        (3, "exit_date", "2026-02-28"),
        (4, "exit_date:C", "not_exit"),
        (5, "exit_date:C", "not_exit"),
    ])
    .await
    .unwrap();
    // One of the two left after all, and the day typed again settles nothing.
    answer(&[(5, "exit_date:C", "2026-03-01")]).await.unwrap();
    let plan = i.dry_run(run, decisions()).await;
    assert_eq!(plan.rows[1].refusal_code, Some("exit_dates_differ"));
    answer(&[(1, "exit_date:C", "2026-03-01")]).await.unwrap();
    let fixed = i.dry_run(run, decisions()).await;
    // Each cell that is not the day recorded is named with its heading.
    let named: Vec<Vec<_>> = (fixed.rows.iter())
        .map(|row| {
            let held = row.deferred.iter().filter(|held| held.route == "not_exit");
            held.map(|held| (held.from.as_deref().unwrap(), held.to.as_deref().unwrap()))
                .collect()
        })
        .collect();
    assert_eq!(
        named,
        [
            vec![],
            vec![],
            vec![(INSURED, "2026-03-31")],
            vec![(INSURED, "2027-01-01")],
            vec![(LEFT, "9999-12-31")],
            vec![],
        ]
    );
    // What the apply writes is what the review showed.
    i.apply(run, &fixed.dry_run_digest).await.unwrap();
    let written: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT employment_status, exit_date FROM employees WHERE org_id = $1 ORDER BY name",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap();
    let left = || ("EXITED".to_owned(), Some("2026-02-28".to_owned()));
    let here = ("ACTIVE".to_owned(), None);
    assert_eq!(written, [left(), left(), left(), left(), here, left()]);
}
