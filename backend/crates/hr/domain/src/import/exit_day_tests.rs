// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::panic)]
use super::*;
use crate::import::detect::tests::sheet;
use crate::import::detect::{MappingSource, SheetDetection, detect};

#[test]
fn a_day_after_is_read_as_the_day_before_it() {
    let read = |day: ExitDay, text: &str| day.last_day(text.to_owned());
    for written in ["2026-03-01", "2026. 3. 1.", "20260301", "46082"] {
        assert_eq!(read(ExitDay::DayAfter, written), "2026-02-28", "{written}");
        assert_eq!(read(ExitDay::LastDay, written), written);
    }
    for unread in ["26.03.01", "soon"] {
        assert_eq!(read(ExitDay::DayAfter, unread), unread);
    }
    for day in [ExitDay::LastDay, ExitDay::DayAfter] {
        assert_eq!(ExitDay::from_code(day.code()), Some(day));
        assert_eq!(serde_json::to_value(day).unwrap(), day.code());
    }
}

/// The form's words and the directory export's key say the day; the form's earlier words and a
/// client's do not.
#[test]
fn only_a_heading_that_says_the_last_working_day_is_not_asked_about() {
    let column = form_spec().columns.iter().find(|c| c.key == EXIT_DATE);
    let column = column.unwrap();
    for says in [&column.label.en, &column.label.ko, "exit_date"] {
        assert!(says_last_day(says), "{says}");
    }
    for open in (column.formerly.iter().map(String::as_str)).chain(["end_date", "Left on", ""]) {
        assert!(!says_last_day(open), "{open}");
    }
}

/// The worker register's export heads one column with each day: the last working day is read, and
/// nothing is asked, whichever stands first.
#[test]
fn beside_a_column_of_last_working_days_the_exit_date_is_not_read() {
    for order in [
        ["Last working day", "exit date"],
        ["exit date", "Last working day"],
    ] {
        let rows: &[&[&str]] = &[&["name", order[0], order[1]]];
        let found = detect(&sheet("Register", rows), &Default::default(), None);
        let SheetDetection::Mapped { columns, .. } = found.unwrap() else {
            panic!("the header was not read");
        };
        let read: Vec<_> = (columns.iter().filter(|c| c.target == Some(EXIT_DATE)))
            .map(|c| (c.label.as_str(), c.source))
            .collect();
        assert_eq!(read, [("Last working day", MappingSource::Catalog)]);
        assert_eq!(open_column(&columns), None);
    }
}
