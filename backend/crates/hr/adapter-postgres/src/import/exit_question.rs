// SPDX-License-Identifier: LicenseRef-Proprietary
//! The one thing a file is asked about an exit column whose heading leaves its day open: whether
//! the date of one of its people is their last working day or the day after it.

use console_hr_domain::import::cells::parse_import_date_checked;
use console_hr_domain::import::detect::ColumnPlan;
use console_hr_domain::import::exit_day::{ExitColumn, ExitColumns, ExitDay, says_last_day};
use console_hr_domain::import::grid::{GridSheet, column_letter};
use console_hr_domain::import::samples::SampleColumn;
use serde_json::{Value, json};

use crate::import::sheet_canonical::Targets;

pub(super) struct ExitQuestion {
    column: u32,
    label: String,
    pub(super) answer: Option<ExitDay>,
    name: String,
    date: time::Date,
    day_before: time::Date,
}

impl ExitQuestion {
    /// The first person under the header whose date comes from an open exit column nobody spoke
    /// for yet, else from one somebody did. A column no person's date comes from is not asked about,
    /// nor is a date that may mean no exit: the dry run asks about it, its day included.
    pub(super) fn of(
        sheet: &GridSheet,
        header_row: u32,
        plans: &[ColumnPlan],
        exits: &ExitColumns,
        two_digit_year_base: Option<time::Date>,
    ) -> Option<Self> {
        let named = plans.iter().find(|c| c.target == Some("name"))?;
        let shown = SampleColumn::new(&named.label, named.target);
        let rows = sheet.rows.iter().filter(|row| row.index > header_row);
        rows.filter_map(|row| {
            let cell = |column| Targets(plans).exit(row, column, two_digit_year_base);
            let (exit, text) = (exits.taken(cell)).filter(|(e, _)| !says_last_day(&e.label))?;
            let date = parse_import_date_checked(&text).ok()?;
            Some(Self {
                column: exit.column,
                label: exit.label.clone(),
                answer: exit.day,
                name: shown.sample(&row.text(named.column))?,
                date,
                day_before: date.previous_day()?,
            })
        })
        .min_by_key(|question| question.answer.is_some())
    }

    /// What the preview says of it, in the response only: the person is never stored with the run.
    pub(super) fn report(&self) -> Value {
        json!({
            "label": self.label,
            "column": column_letter(self.column),
            "name": self.name,
            "date": self.date.to_string(),
            "day_before": self.day_before.to_string(),
            "answer": self.answer,
        })
    }
}

/// The exit columns in the order a row is read, for the run's readers after this one.
pub(super) fn exit_columns(exits: &ExitColumns) -> Value {
    let column = |exit: &ExitColumn| {
        json!({
            "column": column_letter(exit.column),
            "label": exit.label,
            "day": exit.day,
            "open": !says_last_day(&exit.label),
        })
    };
    exits.0.iter().map(column).collect()
}
