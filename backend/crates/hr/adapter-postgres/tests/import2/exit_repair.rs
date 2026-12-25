// SPDX-License-Identifier: LicenseRef-Proprietary
//! A former employee's date corrected in the review is read as their column of the file is.
#![allow(clippy::unwrap_used)]

use console_hr_adapter_postgres::import::cells_repair::ImportCellsRepairRequest;
use console_hr_domain::import::detect::{SheetMappingRequest, WorkbookMappingRequest};
use console_hr_domain::import::exit_day::ExitDay;
use sqlx::PgPool;

use crate::harness::synthetic_identity::{HEADER, synthetic_rrn};
use crate::harness::{decisions, importer, map, table};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_typed_exit_date_is_read_as_the_column_it_corrects(pool: PgPool) {
    let i = importer(pool).await;
    let numbers = ["unread", "differ", "left"].map(synthetic_rrn);
    let file = [table(
        "People",
        0,
        &[
            &[
                "name",
                "hire_date",
                "termination date",
                "Last working day",
                HEADER,
            ],
            &["Synthetic Unread", "2024-01-02", "soon", "", &numbers[0]],
            &[
                "Synthetic Differ",
                "2024-01-02",
                "2026-03-31",
                "2026-02-28",
                &numbers[1],
            ],
            &[
                "Synthetic Left",
                "2024-01-02",
                "2026-03-01",
                "2026-02-28",
                &numbers[2],
            ],
        ],
    )];
    let sheet = SheetMappingRequest {
        exit_day: map(&[("C", ExitDay::DayAfter)]),
        ..Default::default()
    };
    let mapping = WorkbookMappingRequest {
        sheets: map(&[("People", sheet)]),
    };
    let run = i.preview("a.xlsx", &file, &mapping).await.unwrap().run_id;
    let plan = i.dry_run(run, decisions()).await;
    let asked: Vec<_> = (plan.review.items.iter())
        .filter(|item| item.field == Some("exit_date"))
        .map(|item| {
            let (heading, value) = (item.source_column.as_deref(), item.value.as_deref());
            (item.reason, item.cell.as_deref(), heading, value)
        })
        .collect();
    assert_eq!(
        asked,
        [
            ("invalid_date", Some("C2"), Some("termination date"), None),
            (
                "exit_dates_differ",
                Some("D3"),
                None,
                Some("2026-02-28, 2026-03-31")
            ),
        ]
    );
    let typed = |row: usize, date: &str| {
        let fix = map(&[("exit_date", date.to_owned())]);
        (plan.rows[row].source_key.clone(), fix)
    };
    let request = ImportCellsRepairRequest {
        cells: [typed(0, "2026-03-01"), typed(1, "2026-02-27")].into(),
    };
    (i.f.hr)
        .repair_import_cells(i.f.principal.clone(), run, request)
        .await
        .unwrap();
    let fixed = i.dry_run(run, decisions()).await;
    let left: Vec<_> = (fixed.rows.iter())
        .map(|row| row.new_person.as_ref().unwrap().exit_date.as_deref())
        .collect();
    let expected = ["2026-02-28", "2026-02-27", "2026-02-28"];
    assert_eq!(left, expected.map(Some), "{:?}", fixed.review.items);
    // What the apply writes is what the review showed.
    i.apply(run, &fixed.dry_run_digest).await.unwrap();
    let written: Vec<String> =
        sqlx::query_scalar("SELECT exit_date FROM employees WHERE org_id = $1 ORDER BY name DESC")
            .bind(i.org())
            .fetch_all(&i.owner)
            .await
            .unwrap();
    assert_eq!(written, ["2026-02-28", "2026-02-28", "2026-02-27"]);
}
