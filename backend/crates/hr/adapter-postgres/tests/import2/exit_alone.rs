// SPDX-License-Identifier: LicenseRef-Proprietary
//! An insurance or a contract that ended does not say somebody left: such a date beside a blank
//! exit column makes nobody a former employee, never holds up the rest of the file, and is asked
//! about once for its heading.
#![allow(clippy::unwrap_used)]

use console_hr_domain::import::detect::{SheetMappingRequest, WorkbookMappingRequest};
use console_hr_domain::import::exit_day::ExitDay;
use sqlx::PgPool;

use crate::harness::synthetic_identity::{HEADER, synthetic_rrn};
use crate::harness::{Importer, decisions, importer, map, table};

const OTHER: &str = "end_date";
/// Everybody's status and exit date.
const PEOPLE: &str =
    "SELECT name, employment_status, exit_date FROM employees WHERE org_id = $1 ORDER BY name";
const KEPT: &str = "SELECT source_value, mapped FROM import_value_memory WHERE org_id = $1 AND field = 'exit_date'";

async fn upload(i: &Importer, file: &str, people: &[[&str; 3]]) -> uuid::Uuid {
    let numbers: Vec<_> = people.iter().map(|p| synthetic_rrn(p[0])).collect();
    let mut rows = vec![vec!["name", "hire_date", "exit date", OTHER, HEADER]];
    for ([name, exit, other], number) in people.iter().zip(&numbers) {
        rows.push(vec![name, "2024-01-02", exit, other, number]);
    }
    let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    let sheet = SheetMappingRequest {
        exit_day: map(&[("C", ExitDay::LastDay)]),
        ..Default::default()
    };
    let mapping = WorkbookMappingRequest {
        sheets: map(&[("People", sheet)]),
    };
    let sheets = [table("People", 0, &rows)];
    i.preview(file, &sheets, &mapping).await.unwrap().run_id
}

async fn rows<T>(i: &Importer, sql: &'static str) -> Vec<T>
where
    T: for<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> + Send + Unpin,
{
    (sqlx::query_as(sql).bind(i.org()))
        .fetch_all(&i.owner)
        .await
        .unwrap()
}

type Person = (String, String, Option<String>);

fn person(name: &str, status: &str, exit: Option<&str>) -> Person {
    (name.into(), status.into(), exit.map(Into::into))
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_exit_date_beside_a_blank_exit_column_waits_for_an_answer(pool: PgPool) {
    let i = importer(pool).await;
    let people = [
        ["Synthetic Gone", "2026-02-28", "2026-03-01"],
        ["Synthetic Left", "", "2026-03-31"],
        ["Synthetic Stays", "", "2026-03-31"],
    ];
    // Nobody answers: the rest of the file comes in and the two are left out, by name.
    let run = upload(&i, "a.xlsx", &people).await;
    let plan = i.dry_run(run, decisions()).await;
    let asked: Vec<_> = (plan.review.items.iter())
        .filter(|item| item.reason == "exit_unconfirmed")
        .map(|item| {
            let (heading, value) = (item.source_column.as_deref(), item.value.as_deref());
            (item.cell.as_deref(), heading, value)
        })
        .collect();
    let question = |cell| (Some(cell), Some(OTHER), Some("2026-03-31"));
    assert_eq!(asked, [question("D3"), question("D4")]);
    let report = i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!((report.inserted, report.skipped), (1, 2));
    let gone = || person("Synthetic Gone", "EXITED", Some("2026-02-28"));
    assert_eq!(rows::<Person>(&i, PEOPLE).await, [gone()]);

    // The heading's people stay, but for one of them.
    let run = upload(&i, "b.xlsx", &people).await;
    let plan = i.dry_run(run, decisions()).await;
    let mut answers = decisions();
    answers.exit_map = map(&[(OTHER, None)]);
    answers.exit_rows = map(&[(plan.rows[1].source_key.as_str(), Some(ExitDay::LastDay))]);
    let plan = i.dry_run(run, answers).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    let answered = [
        gone(),
        person("Synthetic Left", "EXITED", Some("2026-03-31")),
        person("Synthetic Stays", "ACTIVE", None),
    ];
    assert_eq!(rows::<Person>(&i, PEOPLE).await, answered);
    let kept = || rows::<(String, Option<String>)>(&i, KEPT);
    assert_eq!(kept().await, [(OTHER.to_owned(), None)]);

    // The next file shows the answer, with the date it leaves out, and another one goes before it.
    let next = upload(&i, "c.xlsx", &[["Synthetic Next", "", "2026-04-30"]]).await;
    let plan = i.dry_run(next, decisions()).await;
    let remembered: Vec<_> = plan
        .remembered
        .iter()
        .map(|r| (r.decision, &*r.key))
        .collect();
    assert_eq!(remembered, [("exit_map", OTHER)]);
    assert!((plan.review.items.iter()).any(|item| item.reason == "exit_answered"));
    let unused = &plan.rows[0].deferred;
    assert!(
        (unused.iter()).any(
            |held| (held.route, held.from.as_deref(), held.to.as_deref())
                == ("not_exit", Some(OTHER), Some("2026-04-30"))
        ),
        "{unused:?}"
    );
    let mut answers = decisions();
    answers.exit_map = map(&[(OTHER, Some(ExitDay::DayAfter))]);
    let plan = i.dry_run(next, answers).await;
    let left = plan.rows[0].new_person.as_ref().unwrap();
    assert_eq!(left.exit_date.as_deref(), Some("2026-04-29"));
    let mut elsewhere = decisions();
    elsewhere.exit_rows = map(&[("another run", None)]);
    assert!(i.try_dry_run(next, elsewhere).await.is_err());

    crate::setup_org::roll_back(&i, run).await;
    assert_eq!(kept().await, []);
}
