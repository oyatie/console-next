// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a month close checks before it closes, and how a preflight and a close record show those checks.

use std::collections::BTreeMap;

use console_attendance_domain::records::Mark;
use serde::{Deserialize, Serialize};
use time::Date;
use uuid::Uuid;

time::serde::format_description!(iso_date, Date, "[year]-[month]-[day]");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloseChecks {
    pub open_exceptions: i64,
    pub pending_leave: i64,
    pub already_closed: bool,
    /// The grid's blocking marks in the close's scope, counted by mark. `None` for a close
    /// recorded before they were checked; such a snapshot never makes a month ready.
    pub blocking_marks: Option<BTreeMap<Mark, i64>>,
    /// Who is still at work, also on a shift that began on an earlier day.
    pub still_working: i64,
    /// Person-days before the company started that are without a record or a schedule: they hold nothing, and the
    /// close names them. `None` for a close recorded before they were counted.
    pub before_start: Option<i64>,
    /// Marks for overtime or holiday work that nobody decided, as the grid counts them: they hold nothing, and are
    /// named because the close freezes them. `None` for a close recorded before they were counted.
    pub undecided: Option<i64>,
}
impl CloseChecks {
    #[must_use]
    pub fn ready(&self) -> bool {
        self.open_exceptions == 0
            && !self.already_closed
            && self.still_working == 0
            && self.blocking_marks.as_ref().is_some_and(BTreeMap::is_empty)
    }

    /// The checks as the preflight and a close record show them: each blocking mark on a row
    /// of its own, so a refusal names what holds the month.
    #[must_use]
    pub fn read(&self) -> Vec<CloseCheckRead> {
        let row = |key: &str, ok: bool, warn: Option<bool>, note: Option<String>| CloseCheckRead {
            key: key.into(),
            ok,
            warn,
            note,
            mark: None,
        };
        let mut checks = vec![
            row(
                "open_exceptions",
                self.open_exceptions == 0,
                None,
                Some(self.open_exceptions.to_string()),
            ),
            row(
                "pending_leave",
                true,
                Some(self.pending_leave > 0),
                Some(self.pending_leave.to_string()),
            ),
            row("not_already_closed", !self.already_closed, None, None),
        ];
        match &self.blocking_marks {
            Some(marks) if marks.is_empty() => {
                checks.push(row("blocking_marks", true, None, Some("0".into())));
            }
            Some(marks) => checks.extend(marks.iter().map(|(mark, count)| CloseCheckRead {
                mark: Some(*mark),
                ..row("blocking_marks", false, None, Some(count.to_string()))
            })),
            None => {}
        }
        if self.still_working > 0 {
            let count = self.still_working.to_string();
            checks.push(row("still_working", false, None, Some(count)));
        }
        for (key, count) in [
            ("undecided", self.undecided),
            ("before_start", self.before_start),
        ] {
            if let Some(count) = count.filter(|count| *count > 0) {
                checks.push(row(key, true, Some(true), Some(count.to_string())));
            }
        }
        checks
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloseCheckRead {
    pub key: String,
    pub ok: bool,
    pub warn: Option<bool>,
    pub note: Option<String>,
    /// The blocking mark a `blocking_marks` row counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<Mark>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClosePreflightRead {
    pub month: Date,
    pub branch_id: Option<Uuid>,
    pub checks: Vec<CloseCheckRead>,
    pub can_close: bool,
    pub before_start: Vec<DaysBeforeStart>,
    /// The company still sets itself up and the month holds nothing: it is not offered for closing. One in operation
    /// is, as its first pay run may need the month before its start.
    pub nothing_recorded: bool,
    pub undecided_leave: Vec<UndecidedLeaveRead>,
}

/// Days before the company started that some people have neither a record nor a schedule for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaysBeforeStart {
    #[serde(with = "iso_date")]
    pub from: Date,
    #[serde(with = "iso_date")]
    pub to: Date,
    /// How many of the days from `from` to `to` each of them is short of.
    pub days: i64,
    pub people: i64,
    /// The first three of them; nobody after the fifth line, where people are only counted.
    pub named: Vec<NamedPerson>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedPerson {
    pub employee_id: Uuid,
    pub name: String,
}

/// Leave a month would close over. Read live and never stored with the close.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UndecidedLeaveRead {
    #[serde(skip)]
    pub employee_id: Uuid,
    pub name: String,
    #[serde(with = "iso_date")]
    pub start_date: Date,
    #[serde(with = "iso_date")]
    pub end_date: Date,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn close_requires_no_open_exception() {
        assert!(
            !CloseChecks {
                open_exceptions: 1,
                pending_leave: 0,
                already_closed: false,
                blocking_marks: Some(BTreeMap::new()),
                still_working: 0,
                before_start: Some(0),
                undecided: Some(0),
            }
            .ready()
        );
        assert!(
            CloseChecks {
                open_exceptions: 0,
                pending_leave: 2,
                already_closed: false,
                blocking_marks: Some(BTreeMap::new()),
                still_working: 0,
                before_start: Some(0),
                undecided: Some(0),
            }
            .ready()
        );
    }
    #[test]
    fn undecided_hours_and_days_before_the_start_hold_nothing_and_are_named() {
        let checks = |before_start| CloseChecks {
            open_exceptions: 0,
            pending_leave: 0,
            already_closed: false,
            blocking_marks: Some(BTreeMap::new()),
            still_working: 0,
            before_start,
            undecided: before_start,
        };
        let named = |before_start| {
            assert!(checks(before_start).ready());
            let row = checks(before_start).read().into_iter();
            row.filter(|c| ["undecided", "before_start"].contains(&c.key.as_str()))
                .map(|c| (c.key, c.ok, c.warn, c.note))
                .collect::<Vec<_>>()
        };
        let row = |key: &str| (key.into(), true, Some(true), Some("62".into()));
        assert_eq!(named(Some(62)), [row("undecided"), row("before_start")]);
        assert_eq!(named(Some(0)), []);
        assert_eq!(named(None), []);
    }
    #[test]
    fn close_requires_a_grid_without_blocking_marks_and_names_them() {
        let checks = CloseChecks {
            open_exceptions: 0,
            pending_leave: 0,
            already_closed: false,
            blocking_marks: Some([(Mark::NoSchedule, 22), (Mark::NoRecord, 3)].into()),
            still_working: 0,
            before_start: Some(0),
            undecided: Some(0),
        };
        assert!(!checks.ready());
        let read = checks.read();
        let marks: Vec<_> = read
            .iter()
            .filter(|c| c.key == "blocking_marks")
            .map(|c| (c.mark, c.ok, c.note.as_deref()))
            .collect();
        assert_eq!(
            marks,
            [
                (Some(Mark::NoRecord), false, Some("3")),
                (Some(Mark::NoSchedule), false, Some("22")),
            ]
        );
        let clear = CloseChecks {
            blocking_marks: Some(BTreeMap::new()),
            ..checks.clone()
        };
        assert!(clear.ready());
        let row = clear
            .read()
            .into_iter()
            .find(|c| c.key == "blocking_marks")
            .unwrap();
        assert_eq!(
            (row.ok, row.mark, row.note.as_deref()),
            (true, None, Some("0"))
        );
        let early = CloseChecks {
            still_working: 2,
            ..clear.clone()
        };
        assert!(!early.ready());
        let held = early.read().into_iter().filter(|c| !c.ok);
        let held: Vec<_> = held.map(|c| (c.key, c.mark, c.note)).collect();
        assert_eq!(held, [("still_working".into(), None, Some("2".into()))]);
        // A close taken before marks were checked shows no blocking-mark row, and an unchecked month never closes.
        let unchecked = CloseChecks {
            blocking_marks: None,
            ..checks
        };
        assert!(!unchecked.read().iter().any(|c| c.key == "blocking_marks"));
        assert!(!unchecked.ready());
    }
}
