// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which day a roster's exit column holds. The console records the last working day; a column
//! headed "exit date" holds that day in one company's files and the day after it in another's, so
//! the file is asked once, by one person's date, unless its heading says the last working day.
//!
//! [`ExitColumns`] is the one place that says which columns of a sheet hold the exit date and how
//! each is read. Every exit column is read, so none is set aside for another: a person's date
//! comes from the first of theirs that is filled, and dates that disagree are asked about. A date
//! whose heading does not say the last working day counts by itself only where every other exit
//! column has one too ([`LoneExit`]).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use time::Date;

use super::cells::parse_import_date_checked;
use super::classification::employee_import_target_for_header;
use super::detect::{ColumnPlan, MappingSource, memory_key};
use super::exit_alone::LoneExit;
use super::form::form_spec;
use super::grid::parse_column_letter;
use super::pii::normalize_header_label;

/// The field the exit column fills.
pub const EXIT_DATE: &str = "exit_date";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExitDay {
    /// The last working day itself.
    #[default]
    LastDay,
    /// The day after it.
    DayAfter,
}

impl ExitDay {
    /// The answer as mapping memory keeps it.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::LastDay => "last_day",
            Self::DayAfter => "day_after",
        }
    }

    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        ([Self::LastDay, Self::DayAfter].into_iter()).find(|day| day.code() == code)
    }

    /// The last working day a cell means; text that is no date stays, for the dry run to refuse.
    #[must_use]
    pub fn last_day(self, written: String) -> String {
        let day = (self == Self::DayAfter)
            .then(|| parse_import_date_checked(&written).ok()?.previous_day())
            .flatten();
        day.map_or(written, |day: Date| day.to_string())
    }
}

/// Whether the heading says the last working day: it is the one of the form we give out. Every
/// other heading, however plain, is asked about once and remembered.
#[must_use]
pub fn says_last_day(label: &str) -> bool {
    let mut form = form_spec().columns.iter().filter(|c| c.key == EXIT_DATE);
    form.any(|c| {
        [&c.label.en, &c.label.ko]
            .iter()
            .any(|own| memory_key(own) == memory_key(label))
    })
}

/// One column that holds an exit date. `day`: which day, `None` until somebody says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExitColumn {
    pub column: u32,
    pub label: String,
    pub day: Option<ExitDay>,
}

/// The exit columns of a sheet in the order a person's cells are read: the heading that says the
/// last working day first, then the others as they stand.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExitColumns(pub Vec<ExitColumn>);

/// A person's exit date as their row gives it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ExitRead {
    /// The column the date comes from; with no date, the one a correction belongs to.
    pub column: Option<u32>,
    /// Their last working day; text that is no date as written, and two that disagree together.
    pub date: Option<String>,
    /// The heading of the column when it holds the day after: a date typed over the cell is read
    /// the same way.
    pub day_after: Option<String>,
    /// In place of the date: the dates that may mean no exit, as another exit column is blank.
    pub alone: Vec<LoneExit>,
}

impl ExitColumns {
    /// `given`: the answers for this sheet, by column letter. `before`: the answer an earlier sheet
    /// or file gave for the same heading; another heading's is never used.
    #[must_use]
    pub fn of(
        plans: &[ColumnPlan],
        given: &BTreeMap<String, ExitDay>,
        before: impl Fn(&str) -> Option<ExitDay>,
    ) -> Self {
        let exits = plans.iter().filter(|c| c.target == Some(EXIT_DATE));
        let (mut said, open): (Vec<_>, Vec<_>) = exits
            .map(|plan| ExitColumn {
                column: plan.column,
                label: plan.label.clone(),
                day: if says_last_day(&plan.label) {
                    Some(ExitDay::LastDay)
                } else {
                    given_for(plan, given).or_else(|| before(&plan.label))
                },
            })
            .partition(|exit| says_last_day(&exit.label));
        said.extend(open);
        Self(said)
    }

    /// The column a person's date is taken from, with its text: the first that is not blank.
    /// `cell`: the text under a column. None where the dates stand alone.
    pub fn taken(&self, cell: impl Fn(u32) -> Option<String>) -> Option<(&ExitColumn, String)> {
        let first = self.first(&cell);
        first.filter(|_| self.alone(&cell).is_empty())
    }

    fn first(&self, cell: impl Fn(u32) -> Option<String>) -> Option<(&ExitColumn, String)> {
        self.0
            .iter()
            .find_map(|exit| Some((exit, cell(exit.column)?)))
    }

    /// The dates of a row whose first one has a heading that leaves its day open, while another
    /// exit column holds none.
    fn alone(&self, cell: impl Fn(u32) -> Option<String>) -> Vec<LoneExit> {
        let is_date = |text: &String| parse_import_date_checked(text).is_ok();
        let open = (self.first(&cell))
            .is_some_and(|(exit, text)| !says_last_day(&exit.label) && is_date(&text));
        let dates: Vec<_> = (self.0.iter())
            .filter_map(|exit| {
                Some(LoneExit {
                    label: exit.label.clone(),
                    date: cell(exit.column).filter(is_date)?,
                    day: exit.day,
                    stays: false,
                })
            })
            .collect();
        if open && dates.len() < self.0.len() {
            dates
        } else {
            Vec::new()
        }
    }

    #[must_use]
    pub fn read(&self, cell: impl Fn(u32) -> Option<String>) -> ExitRead {
        let taken = self.first(&cell);
        let from = taken.as_ref().map(|(exit, _)| *exit).or(self.0.first());
        let alone = self.alone(&cell);
        if !alone.is_empty() {
            return ExitRead {
                column: from.map(|exit| exit.column),
                alone,
                ..ExitRead::default()
            };
        }
        let day = from.and_then(|exit| exit.day).unwrap_or_default();
        let mut read = ExitRead {
            column: from.map(|exit| exit.column),
            date: None,
            day_after: (from.filter(|_| day == ExitDay::DayAfter)).map(|exit| exit.label.clone()),
            alone,
        };
        let Some((from, text)) = taken else {
            return read;
        };
        let date = |text: &str| parse_import_date_checked(text).ok();
        let written = date(&text);
        let last = day.last_day(text);
        let mut others = (self.0.iter())
            .filter(|exit| exit.column != from.column)
            .filter_map(|exit| Some((exit, date(&cell(exit.column)?)?)));
        // A heading that leaves the day open may mean the day before the one it holds.
        let differs = date(&last).and_then(|last| {
            others.find(|(exit, other)| {
                *other != last && (says_last_day(&exit.label) || other.previous_day() != Some(last))
            })
        });
        read.date = Some(last);
        if let (Some(written), Some((_, other))) = (written, differs) {
            read.date = Some(format!("{written}, {other}"));
            read.day_after = None;
        }
        read
    }
}

/// Whether an exit date's text is two dates that disagree, as [`ExitColumns::read`] puts them.
#[must_use]
pub fn dates_differ(text: &str) -> bool {
    let date = |text: &str| parse_import_date_checked(text).is_ok();
    text.split_once(", ")
        .is_some_and(|(one, other)| date(one) && date(other))
}

fn given_for(plan: &ColumnPlan, given: &BTreeMap<String, ExitDay>) -> Option<ExitDay> {
    (given.iter())
        .find(|(letter, _)| parse_column_letter(letter) == Some(plan.column))
        .map(|(_, day)| *day)
}

fn exit_heading(label: &str) -> bool {
    employee_import_target_for_header(&normalize_header_label(label)) == Some(EXIT_DATE)
}

/// What a confirmed sheet's answers add to the mapping memory, each under its own heading: the day
/// a column holds, or that a person left the heading out.
#[must_use]
pub fn answers(
    plans: &[ColumnPlan],
    given: &BTreeMap<String, ExitDay>,
) -> Vec<(String, Option<String>)> {
    (plans.iter().filter(|plan| !plan.label.trim().is_empty()))
        .filter_map(|plan| {
            let answer = match plan.target {
                Some(EXIT_DATE) => Some(given_for(plan, given)?.code().to_owned()),
                None if plan.source == MappingSource::Operator && exit_heading(&plan.label) => None,
                _ => return None,
            };
            Some((exit_day_memory_key(&plan.label), answer))
        })
        .collect()
}

/// Whether the memory leaves an exit heading out for another column's sake only. A sheet was once
/// read from one exit column, and saving it left out the others' headings; a person's own "left
/// out" is kept beside the heading's answer.
#[must_use]
pub fn left_out_for_another(label: &str, memory: &BTreeMap<String, Option<String>>) -> bool {
    exit_heading(label) && memory.get(&exit_day_memory_key(label)) != Some(&None)
}

/// The mapping-memory key of the answer for an exit column of this heading. Header keys never
/// hold `:`, so the two never collide; the memory keeps 100 characters of a key.
#[must_use]
pub fn exit_day_memory_key(label: &str) -> String {
    let key = format!("exit_day:{}", memory_key(label));
    key.chars().take(100).collect()
}

#[cfg(test)]
#[path = "exit_day_tests.rs"]
mod tests;
