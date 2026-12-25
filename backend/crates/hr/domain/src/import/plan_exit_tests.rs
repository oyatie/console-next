// SPDX-License-Identifier: LicenseRef-Proprietary
//! What becomes of a person by what their exit columns hold and what was answered for each.
use super::{World, person, row};
use crate::import::exit_day::ExitDay::{self, DayAfter, LastDay, NotExit};
use crate::import::exit_day::tests::{TODAY, cells};
use crate::import::exit_day::{EXIT_DATE, NOT_EXIT, answer_key};
use crate::import::plan::{Decisions, ImportRow, PlannedRow};
use crate::import::plan_cells_id::current_people;
use crate::import::review::review_queue;

/// Our form's heading, another one, and a third.
const OWN: &str = "Last working day";
const LEFT: &str = "Left on";
const INSURED: &str = "Insurance ended";
const FEB_27: &str = "2026-02-27";
const FEB_28: &str = "2026-02-28";
const MAR_01: &str = "2026-03-01";
const TEXT: &str = "26.12.31";
/// Nothing, two days that follow each other, and text that is no date.
const CELLS: [&str; 4] = ["", FEB_28, MAR_01, TEXT];
const ANSWERS: [ExitDay; 3] = [LastDay, DayAfter, NotExit];

const WORKS: &str = "works";
/// Held at the text that is no date.
const UNREAD: &str = "two_digit_year";
/// Held with every date shown.
const DIFFER: &str = "exit_dates_differ";

type Cell<'a> = (&'a str, &'a str, Option<ExitDay>);
/// What became of a person, and the cells named as not taken over.
type Result = (String, Vec<(String, String)>);

fn file_row(rows: &[Cell]) -> ImportRow {
    ImportRow {
        exit_cells: cells(rows),
        ..row("a", Some("E-9"), "Synthetic Person")
    }
}

/// The person's last working day, that they work here, or why they are held.
fn result(plan: &PlannedRow) -> Result {
    let is = match (plan.refusal_code, &plan.new_person) {
        (None, Some(person)) => person.exit_date.clone().unwrap_or(WORKS.into()),
        (code, _) => code.unwrap_or(plan.outcome).into(),
    };
    let named = (plan.deferred.iter())
        .filter(|held| held.route == "not_exit")
        .map(|held| (held.from.clone().unwrap(), held.to.clone().unwrap()))
        .collect();
    (is, named)
}

fn answered(answers: &[(String, &str)]) -> Decisions {
    let answers = answers
        .iter()
        .map(|(key, text)| (key.clone(), (*text).into()));
    let mut decisions = Decisions::default();
    decisions.cells.insert("a".into(), answers.collect());
    decisions
}

fn planned(file: &[Cell], answers: &[(String, &str)]) -> Result {
    let row = file_row(file);
    let decisions = answered(answers);
    let current = current_people(std::slice::from_ref(&row), &decisions, TODAY);
    let result = result(&World::new(Vec::new()).plan(&[row], &decisions)[0]);
    // The row limit counts whoever works here, and never stops a question.
    assert_eq!(current, usize::from(result.0 == WORKS), "{file:?}");
    result
}

/// By the cell of our own column (down) and of another one (across), for each answer about the
/// other. The first line is a file, or a person, with the other column alone, and the first cell
/// of each line one with ours alone.
const TABLE: [(ExitDay, [[&str; 4]; 4]); 3] = [
    (
        LastDay,
        [
            [WORKS, FEB_28, MAR_01, UNREAD],
            [FEB_28, FEB_28, DIFFER, UNREAD],
            [MAR_01, DIFFER, MAR_01, UNREAD],
            [UNREAD, UNREAD, UNREAD, UNREAD],
        ],
    ),
    (
        DayAfter,
        [
            [WORKS, FEB_27, FEB_28, UNREAD],
            [FEB_28, DIFFER, FEB_28, UNREAD],
            [MAR_01, DIFFER, DIFFER, UNREAD],
            [UNREAD, UNREAD, UNREAD, UNREAD],
        ],
    ),
    (
        NotExit,
        [
            [WORKS, WORKS, WORKS, WORKS],
            [FEB_28, FEB_28, FEB_28, FEB_28],
            [MAR_01, MAR_01, MAR_01, MAR_01],
            [UNREAD, UNREAD, UNREAD, UNREAD],
        ],
    ),
];

#[test]
fn a_person_leaves_by_the_answered_columns_alone_and_no_date_disappears() {
    for (answer, lines) in TABLE {
        for (own, line) in CELLS.into_iter().zip(lines) {
            for (other, expected) in CELLS.into_iter().zip(line) {
                let held = [UNREAD, DIFFER].contains(&expected);
                let cell = (LEFT, other, Some(answer));
                // Another heading answered "last working day" is read as our own is.
                let ours = [(OWN, own, None), (INSURED, own, Some(LastDay))];
                let mut files: Vec<Vec<Cell>> = Vec::new();
                for ours in ours {
                    files.extend([vec![ours, cell], vec![cell, ours]]);
                }
                if own.is_empty() {
                    files.push(vec![cell]);
                }
                let listed = answer == NotExit && !other.is_empty() && !held;
                let named = listed.then(|| (LEFT.to_owned(), other.to_owned()));
                let expected = (expected.to_owned(), Vec::from_iter(named));
                for file in files {
                    assert_eq!(planned(&file, &[]), expected, "{file:?}");
                }
            }
        }
    }
}

/// Every row of three columns, by their cells and answers.
fn every_file() -> impl Iterator<Item = [Cell<'static>; 3]> {
    let cells = || (CELLS.into_iter()).flat_map(|text| ANSWERS.map(|day| (text, Some(day))));
    CELLS.into_iter().flat_map(move |own| {
        cells().flat_map(move |(left, left_is)| {
            cells().map(move |(insured, insured_is)| {
                [
                    (OWN, own, None),
                    (LEFT, left, left_is),
                    (INSURED, insured, insured_is),
                ]
            })
        })
    })
}

/// No order of the columns changes what becomes of a person or what is named, and one that is no
/// exit changes neither the day nor whether the person is held.
#[test]
fn no_column_goes_before_another() {
    let sorted = |file: &[Cell]| {
        let (is, mut named) = planned(file, &[]);
        named.sort();
        (is, named)
    };
    for file in every_file() {
        let [a, b, c] = file;
        let read = sorted(&file);
        for order in [[a, c, b], [b, a, c], [b, c, a], [c, a, b], [c, b, a]] {
            assert_eq!(sorted(&order), read, "{order:?}");
        }
        if c.2 == Some(NotExit) {
            assert_eq!(sorted(&[a, b]).0, read.0, "{file:?}");
        }
    }
}

/// A date put in place of a cell is what that text in the file would be, whatever the other cells
/// hold: it settles nothing they contradict. "Not an exit" there is the column's own answer for
/// this person, and the cell is named.
#[test]
fn an_answer_for_a_cell_is_what_the_file_would_say() {
    for file in every_file() {
        for (at, column) in ["B", "C", "D"].into_iter().enumerate() {
            if file[at].1.is_empty() {
                continue;
            }
            for typed in [FEB_28, MAR_01, TEXT] {
                let mut corrected = file;
                corrected[at].1 = typed;
                let read = planned(&file, &[(answer_key(column), typed)]);
                // A cell that is no exit keeps its text in the list.
                let unread = file[at].2 == Some(NotExit);
                let expected = planned(if unread { &file } else { &corrected }, &[]);
                assert_eq!(read.0, expected.0, "{file:?} {column} {typed}");
            }
            let mut other = file;
            if at == 0 {
                // Our own column is never asked about, so the answer is told by another heading.
                other[0].0 = "End";
            }
            other[at].2 = Some(NotExit);
            let (is, named) = planned(&file, &[(answer_key(column), NOT_EXIT)]);
            let (expected, others) = planned(&other, &[]);
            assert_eq!(is, expected, "{file:?} {column}");
            assert_eq!(named.len(), others.len(), "{file:?} {column}");
        }
    }
}

/// "Still works here" for each cell of a person brings them in, held or not, and each is listed.
#[test]
fn a_person_who_still_works_here_comes_in_whatever_their_cells_hold() {
    for file in every_file() {
        let answers = ["B", "C", "D"].map(|column| (answer_key(column), NOT_EXIT));
        let (is, named) = planned(&file, &answers);
        let filled = file.iter().filter(|cell| !cell.1.is_empty()).count();
        assert_eq!((is.as_str(), named.len()), (WORKS, filled), "{file:?}");
    }
}

/// Somebody who did leave under a column that holds no exit gets the last working day itself,
/// before the import; a day the file gives them elsewhere is contradicted like any other.
#[test]
fn a_last_working_day_can_be_given_beside_a_date_that_is_no_exit() {
    let given = |file: &[Cell], date| planned(file, &[(EXIT_DATE.to_owned(), date)]);
    let insured = (INSURED, "2027-01-01", Some(NotExit));
    let listed = vec![(INSURED.to_owned(), "2027-01-01".to_owned())];
    assert_eq!(given(&[insured], FEB_28), (FEB_28.into(), listed.clone()));
    assert_eq!(given(&[], FEB_28), (FEB_28.into(), Vec::new()));
    let own = (OWN, FEB_28, None);
    assert_eq!(given(&[insured, own], MAR_01).0, DIFFER);
    assert_eq!(given(&[insured, own], FEB_28), (FEB_28.into(), listed));
}

/// The employment status, the hire date and a person on file, beside what the exit columns say.
#[test]
fn an_exit_date_is_checked_against_what_else_the_row_says() {
    let left = (LEFT, MAR_01, Some(DayAfter));
    let coming = (LEFT, "2027-02-01", Some(LastDay));
    let insured = (INSURED, "2027-01-01", Some(NotExit));
    let text = (LEFT, "still here", Some(LastDay));
    let works = answered(&[(answer_key("B"), NOT_EXIT)]);
    let typed = answered(&[(EXIT_DATE.to_owned(), FEB_28)]);
    let none = Decisions::default();
    for (cell, status, hired, decisions, expected) in [
        (left, "EXITED", "2024-03-04", &none, FEB_28),
        (coming, "EXITED", "2024-03-04", &none, "2027-02-01"),
        // No last working day for somebody the file says has left: asked for, and typed.
        (insured, "EXITED", "2024-03-04", &none, "exit_date_required"),
        (insured, "EXITED", "2024-03-04", &typed, FEB_28),
        (text, "EXITED", "2024-03-04", &works, "exit_date_required"),
        // An exit date, past or coming, against "works here".
        (left, "ACTIVE", "2024-03-04", &none, "status_conflict"),
        (coming, "ACTIVE", "2024-03-04", &none, "status_conflict"),
        (coming, "ACTIVE", "2024-03-04", &works, WORKS),
        (text, "ACTIVE", "2024-03-04", &works, WORKS),
        (insured, "ACTIVE", "2024-03-04", &none, WORKS),
        // Hired on the day after the last working day.
        (left, "", MAR_01, &none, "invalid_date"),
        (left, "", FEB_28, &none, FEB_28),
    ] {
        let row = ImportRow {
            status: (!status.is_empty()).then(|| status.to_owned()),
            hire_date: Some(hired.into()),
            ..file_row(&[cell])
        };
        let plan = World::new(Vec::new()).plan(&[row], decisions);
        assert_eq!(result(&plan[0]).0, expected, "{cell:?} {status} {hired}");
    }
}

/// The import changes nobody on file: a date makes no exit, and none makes no rehire.
#[test]
fn a_person_on_file_keeps_their_record_and_each_date_is_named() {
    let gone = || {
        let mut gone = person("E-1", "Synthetic Person", "EXITED");
        gone.exit_date = Some(time::macros::date!(2026 - 02 - 28));
        gone
    };
    let works = || person("E-1", "Synthetic Person", "ACTIVE");
    let insured = (INSURED, "2027-01-01", Some(NotExit));
    for (on_file, cell, routes) in [
        (works(), (LEFT, MAR_01, Some(LastDay)), vec!["exit_case"]),
        (works(), (LEFT, MAR_01, Some(DayAfter)), vec!["exit_case"]),
        (works(), insured, vec!["not_exit"]),
        (works(), (LEFT, "", Some(LastDay)), vec![]),
        (gone(), (LEFT, MAR_01, Some(DayAfter)), vec![]),
        (gone(), (LEFT, MAR_01, Some(LastDay)), vec!["correction"]),
        (gone(), insured, vec!["rehire", "not_exit"]),
        (gone(), (LEFT, "", Some(LastDay)), vec!["rehire"]),
    ] {
        let row = ImportRow {
            employee_number: Some("E-1".into()),
            rrn_hmac_v2: None,
            ..file_row(&[cell])
        };
        let plan = &World::new(vec![on_file]).plan(&[row], &Decisions::default())[0];
        assert_eq!(plan.outcome, "unchanged", "{cell:?}");
        let exits = plan.deferred.iter();
        let exits = exits.filter(|held| [EXIT_DATE, "employment_status"].contains(&held.field));
        assert_eq!(exits.map(|held| held.route).collect::<Vec<_>>(), routes);
    }
}

/// Everybody is served with every filled exit cell and its heading, taken over or not; the queue
/// shows the dates that disagree, and leaves a date that is no exit to that list.
#[test]
fn a_person_is_shown_with_every_exit_cell() {
    let own = (OWN, MAR_01, None);
    let left = (LEFT, MAR_01, Some(DayAfter));
    let insured = (INSURED, "2027-01-01", Some(NotExit));
    let served = |file: &[Cell]| {
        let plans = World::new(Vec::new()).plan(&[file_row(file)], &Decisions::default());
        let queue = review_queue(&[file_row(file)], &plans, &[], &|_, _| None);
        let mut reasons = queue.items.iter().map(|item| item.reason);
        assert!(reasons.all(|reason| reason != "deferred_change"));
        let asked = queue.items.into_iter().find(|item| item.reason == DIFFER);
        let shown = plans[0].exit_cells.iter().map(|cell| cell.label.clone());
        (shown.collect::<Vec<_>>(), asked.and_then(|item| item.value))
    };
    let both = "Last working day 2026-03-01, Left on 2026-03-01".to_owned();
    let all = [OWN, LEFT, INSURED].map(str::to_owned).to_vec();
    assert_eq!(served(&[own, left, insured]), (all.clone(), Some(both)));
    let text = (LEFT, "still here", Some(DayAfter));
    assert_eq!(served(&[own, text, insured]), (all, None));
    let two = [OWN, INSURED].map(str::to_owned).to_vec();
    assert_eq!(served(&[own, insured]), (two, None));
    assert_eq!(served(&[own]), (vec![OWN.to_owned()], None));
}
