// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a roster's exit columns hold. The console records the last working day. A column headed
//! "exit date" holds that day in one company's files and the day after it in another's, and a
//! column with the end of an insurance or a contract holds no exit at all, so each column is asked
//! about for its own sheet and file, unless its heading is the one our form gives it. Nothing is
//! remembered and no column goes before another: what is not the date of a person's exit is listed.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use time::Date;

use super::cells::{DateParseError, parse_import_date_checked, years_from};
use super::classification::employee_import_target_for_header;
use super::detect::{ColumnPlan, memory_key};
use super::form::form_spec;
use super::grid::{column_letter, parse_column_letter};
use super::pii::normalize_header_label;
use super::plan::{Deferred, ImportRow, PlannedRow};

/// The field the exit columns fill.
pub const EXIT_DATE: &str = "exit_date";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExitDay {
    /// The last working day itself.
    #[default]
    LastDay,
    /// The day after it.
    DayAfter,
    /// Another date: a person with one still works here.
    NotExit,
}

/// What a person answers for one cell that says no exit: whoever it belongs to still works here.
pub const NOT_EXIT: &str = "not_exit";

/// A day further ahead than this stands for "no end" (9999-12-31), so it is no date.
const LATEST_YEARS: i32 = 50;

/// The date an exit cell's text says, if it is one.
#[must_use]
pub fn said_date(text: &str, today: Date) -> Option<Date> {
    let date = parse_import_date_checked(text).ok();
    date.filter(|date| *date <= years_from(today, LATEST_YEARS))
}

/// Whether the heading is the one our form gives its exit column.
#[must_use]
pub fn says_last_day(label: &str) -> bool {
    let mut form = form_spec().columns.iter().filter(|c| c.key == EXIT_DATE);
    form.any(|c| {
        [&c.label.en, &c.label.ko]
            .iter()
            .any(|own| memory_key(own) == memory_key(label))
    })
}

/// Whether the catalog reads a column of this heading as an exit date. A person's "left out" of an
/// earlier file never hides one.
#[must_use]
pub fn exit_heading(label: &str) -> bool {
    employee_import_target_for_header(&normalize_header_label(label)) == Some(EXIT_DATE)
}

/// One column that may hold an exit date. `day`: what it holds, `None` until somebody says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExitColumn {
    pub column: u32,
    pub label: String,
    /// The heading a person can find it by: its letter if it has none, and with it if another exit
    /// column of the sheet has the same.
    pub name: String,
    pub day: Option<ExitDay>,
}

/// The exit columns of a sheet, as they stand.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExitColumns(pub Vec<ExitColumn>);

/// A filled cell of an exit column.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ExitCell {
    /// Its column's letter; empty for a last working day given for the person beside the file.
    pub column: String,
    /// Its column's name.
    pub label: String,
    pub text: String,
    /// What its column holds.
    pub day: ExitDay,
    /// What a person put in its place: a date, or [`NOT_EXIT`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    /// The last working day it means; `None` for no exit and for text that is no date.
    pub last: Option<String>,
}

impl ExitCell {
    fn is_exit(&self) -> bool {
        self.day != ExitDay::NotExit && self.answer.as_deref() != Some(NOT_EXIT)
    }

    /// The text that counts: the answer, else the file's.
    fn read(&self) -> &str {
        self.answer.as_deref().unwrap_or(&self.text)
    }

    /// Reads `text`, the cell's own as its day is known by now.
    fn dated(mut self, text: &str, today: Date) -> Self {
        let date = said_date(text, today).filter(|_| self.is_exit());
        let last = match self.day {
            ExitDay::DayAfter => date.and_then(Date::previous_day),
            _ => date,
        };
        self.last = last.map(|day| day.to_string());
        self
    }
}

impl ExitColumns {
    /// `given`: the answers for this sheet, by column letter.
    #[must_use]
    pub fn of(plans: &[ColumnPlan], given: &BTreeMap<String, ExitDay>) -> Self {
        let exits: Vec<_> = (plans.iter())
            .filter(|c| c.target == Some(EXIT_DATE))
            .map(|plan| (plan, normalize_header_label(&plan.label)))
            .collect();
        let column = |(plan, heading): &(&ColumnPlan, String)| {
            let letter = column_letter(plan.column);
            let mut answers = given.iter();
            let answer = answers.find(|(at, _)| parse_column_letter(at) == Some(plan.column));
            ExitColumn {
                column: plan.column,
                label: plan.label.clone(),
                name: match exits.iter().filter(|(_, other)| other == heading).count() {
                    _ if heading.is_empty() => letter,
                    1 => plan.label.clone(),
                    _ => format!("{} ({letter})", plan.label),
                },
                day: if says_last_day(&plan.label) {
                    Some(ExitDay::LastDay)
                } else {
                    answer.map(|(_, day)| *day)
                },
            }
        };
        Self(exits.iter().map(column).collect())
    }

    /// A row's filled exit cells. `cell`: the text under a column, and the date it is read as.
    #[must_use]
    pub fn cells(
        &self,
        cell: impl Fn(u32) -> Option<(String, String)>,
        today: Date,
    ) -> Vec<ExitCell> {
        let filled = |exit: &ExitColumn| {
            let (text, read) = cell(exit.column)?;
            let cell = ExitCell {
                column: column_letter(exit.column),
                label: exit.name.clone(),
                text,
                day: exit.day.unwrap_or_default(),
                ..ExitCell::default()
            };
            Some(cell.dated(&read, today))
        };
        self.0.iter().filter_map(filled).collect()
    }
}

/// A person's last working day by their exit cells, or why it cannot be said: text that is no date
/// is corrected first, then all of them have to mean one day. No column goes before another.
///
/// # Errors
/// `invalid_date`, `two_digit_year` or `exit_dates_differ`.
pub fn last_day(cells: &[ExitCell]) -> Result<Option<String>, &'static str> {
    let exits: Vec<_> = cells.iter().filter(|cell| cell.is_exit()).collect();
    let mut unread = exits.iter().filter(|cell| cell.last.is_none()).peekable();
    if unread.peek().is_some() {
        let short = |cell: &&ExitCell| {
            parse_import_date_checked(cell.read()) == Err(DateParseError::TwoDigitYear)
        };
        return Err(if unread.all(short) {
            "two_digit_year"
        } else {
            "invalid_date"
        });
    }
    let days: BTreeSet<_> = exits.iter().filter_map(|cell| cell.last.clone()).collect();
    if days.len() > 1 {
        return Err("exit_dates_differ");
    }
    Ok(days.into_iter().next())
}

/// The exit date a row is staged with: the last working day, or the texts that do not say one.
#[must_use]
pub fn staged(cells: &[ExitCell]) -> Option<String> {
    last_day(cells).unwrap_or_else(|_| Some(texts(cells, |cell| cell.read().to_owned())))
}

/// The cell to look at for a row's exit date: one that is no date before the others.
#[must_use]
pub fn shown(cells: &[ExitCell]) -> Option<&ExitCell> {
    let exits = cells.iter().filter(|cell| cell.is_exit());
    exits.min_by_key(|cell| cell.last.is_some())
}

fn texts(cells: &[ExitCell], text: impl Fn(&ExitCell) -> String) -> String {
    let exits = cells.iter().filter(|cell| cell.is_exit());
    exits.map(text).collect::<Vec<_>>().join(", ")
}

/// The exit cells of a row that is held, each with its heading, for a person to say which is right.
pub(super) fn asked(cells: &[ExitCell]) -> String {
    texts(cells, |cell| {
        format!("{} {}", cell.label, cell.read()).trim().to_owned()
    })
}

/// The answer key of one exit cell among a row's corrections.
#[must_use]
pub fn answer_key(column: &str) -> String {
    format!("{EXIT_DATE}:{column}")
}

/// Reads the row's exit date with what a person answered for it. An answer for a cell means what
/// the same text in the file would; [`NOT_EXIT`] is that column's "not an exit date" for this
/// person alone. A last working day given for the person is one more cell beside the file's.
pub(super) fn settle(row: &mut ImportRow, answers: Option<&BTreeMap<String, String>>, today: Date) {
    let answer = |key: &str| {
        let text = answers?.get(key)?.trim();
        (!text.is_empty()).then(|| text.to_owned())
    };
    for cell in &mut row.exit_cells {
        if let Some(text) = answer(&answer_key(&cell.column)) {
            cell.answer = Some(text.clone());
            *cell = std::mem::take(cell).dated(&text, today);
        }
    }
    if let Some(text) = answer(EXIT_DATE) {
        let given = ExitCell {
            text: text.clone(),
            ..ExitCell::default()
        };
        row.exit_cells.push(given.dated(&text, today));
    }
    // A run staged by the release before has its exit date alone.
    if !row.exit_cells.is_empty() {
        let read = last_day(&row.exit_cells);
        row.exit_unread = read.as_ref().err().copied();
        row.exit_date = read.unwrap_or_default();
    }
}

/// Hands the row's exit cells on, for a person to answer each, and names one that does not mean the
/// day recorded among what the import did not take over, as no field of ours holds it.
pub(super) fn name_unused(row: &ImportRow, planned: &mut PlannedRow) {
    if planned.outcome == "excluded" {
        return;
    }
    planned.exit_cells.clone_from(&row.exit_cells);
    if matches!(planned.outcome, "refused" | "unresolved_identity") {
        return;
    }
    let exit = (row.exit_date.as_deref())
        .and_then(|text| Some(parse_import_date_checked(text).ok()?.to_string()));
    let unused = (row.exit_cells.iter())
        .filter(|cell| cell.last.is_none() || cell.last != exit)
        .map(|cell| Deferred {
            field: EXIT_DATE,
            from: Some(cell.label.clone()),
            to: Some(cell.text.clone()),
            route: "not_exit",
        });
    planned.deferred.extend(unused);
}

#[cfg(test)]
#[path = "exit_day_tests.rs"]
pub(super) mod tests;
