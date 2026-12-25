// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
use time::macros::date;

use super::ExitDay::{DayAfter, LastDay, NotExit};
use super::*;
use crate::import::detect::MappingSource;
use crate::import::form::form_spec;

pub(in crate::import) const TODAY: Date = date!(2026 - 10 - 05);

/// A row's exit cells as `(heading, text, answer about the column)`, read as the import reads them.
pub(in crate::import) fn cells(cells: &[(&str, &str, Option<ExitDay>)]) -> Vec<ExitCell> {
    let plans: Vec<_> = (1..)
        .zip(cells)
        .map(|(column, (label, ..))| ColumnPlan {
            column,
            label: (*label).to_owned(),
            target: Some(EXIT_DATE),
            source: MappingSource::Operator,
        })
        .collect();
    let given = (1..).zip(cells);
    let given = given
        .filter_map(|(column, (.., day))| Some((column_letter(column), (*day)?)))
        .collect();
    let text = |column: u32| {
        let text = cells[column as usize - 1].1;
        (!text.is_empty()).then(|| (text.to_owned(), text.to_owned()))
    };
    ExitColumns::of(&plans, &given).cells(text, TODAY)
}

#[test]
fn a_day_after_is_read_as_the_day_before_it() {
    let read = |day, text| last_day(&cells(&[("Left on", text, Some(day))]));
    for written in ["2026-03-01", "2026. 3. 1.", "20260301", "46082"] {
        assert_eq!(read(DayAfter, written), Ok(Some("2026-02-28".into())));
        assert_eq!(read(LastDay, written), Ok(Some("2026-03-01".into())));
        assert_eq!(read(NotExit, written), Ok(None));
    }
}

/// A day that stands for "no end" is text, as a word is; a coming exit is a date.
#[test]
fn text_and_a_day_for_no_end_say_no_date() {
    for (text, read) in [
        ("26.12.31", Err("two_digit_year")),
        ("still here", Err("invalid_date")),
        ("-", Err("invalid_date")),
        ("#N/A", Err("invalid_date")),
        ("9999-12-31", Err("invalid_date")),
        ("2076-10-06", Err("invalid_date")),
        ("2076-10-05", Ok(Some("2076-10-05".into()))),
        ("2027-01-31", Ok(Some("2027-01-31".into()))),
    ] {
        let cells = cells(&[("Left on", text, Some(LastDay))]);
        assert_eq!(last_day(&cells), read, "{text}");
        assert_eq!(staged(&cells).as_deref(), Some(text));
    }
}

/// The form's own words alone say the day: its earlier words, the plain export's field name, a
/// client's heading and a column without one do not.
#[test]
fn only_the_forms_own_heading_is_not_asked_about() {
    let column = form_spec().columns.iter().find(|c| c.key == EXIT_DATE);
    let column = column.unwrap();
    for own in [&column.label.en, &column.label.ko] {
        assert!(says_last_day(own), "{own}");
        // Nor can an answer change what it holds.
        let read = last_day(&cells(&[(own, "2026-03-01", Some(DayAfter))]));
        assert_eq!(read, Ok(Some("2026-03-01".into())));
    }
    let others = ["exit_date", "end_date", "Left on", ""];
    for open in (column.formerly.iter().map(String::as_str)).chain(others) {
        assert!(!says_last_day(open), "{open}");
    }
}

/// A column that its heading alone does not find is named with its letter.
#[test]
fn a_repeated_or_missing_heading_is_named_with_its_letter() {
    let day = "2026-03-01";
    let cells = cells(&[
        ("Left on", day, Some(LastDay)),
        ("Left  on", day, Some(DayAfter)),
        ("Insured", day, Some(NotExit)),
        ("", day, Some(NotExit)),
    ]);
    let names: Vec<_> = cells.iter().map(|cell| cell.label.as_str()).collect();
    assert_eq!(names, ["Left on (B)", "Left  on (C)", "Insured", "E"]);
}

/// The cell pointed at is the one to correct first.
#[test]
fn text_that_is_no_date_is_shown_before_a_date() {
    let column = |rows: &[(&str, &str, Option<ExitDay>)]| {
        let cells = cells(rows);
        shown(&cells).map(|cell| cell.column.clone())
    };
    let date = ("Left on", "2026-03-01", Some(LastDay));
    let text = ("Insured", "soon", Some(DayAfter));
    let other = ("Insured", "soon", Some(NotExit));
    assert_eq!(column(&[date, text]).as_deref(), Some("C"));
    assert_eq!(column(&[other, date]).as_deref(), Some("C"));
    assert_eq!(column(&[other]), None);
}
