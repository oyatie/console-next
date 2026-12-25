// SPDX-License-Identifier: LicenseRef-Proprietary
//! The one thing a file is asked about its exit column when the heading leaves it open: whether
//! the date of one of its people is their last working day or the day after it.

use console_hr_domain::import::cells::parse_import_date_checked;
use console_hr_domain::import::detect::ColumnPlan;
use console_hr_domain::import::exit_day::{ExitDay, open_column};
use console_hr_domain::import::grid::{GridSheet, column_letter};
use console_hr_domain::import::samples::SampleColumn;
use serde_json::{Value, json};

use crate::import::sheet_canonical::read_date;

pub(super) struct ExitQuestion {
    column: u32,
    pub(super) label: String,
    name: String,
    date: time::Date,
    day_before: time::Date,
}

impl ExitQuestion {
    /// The first person under the header with a date in an open exit column; a column without one
    /// changes nobody's day, so nothing is asked.
    pub(super) fn of(
        sheet: &GridSheet,
        header_row: u32,
        plans: &[ColumnPlan],
        two_digit_year_base: Option<time::Date>,
    ) -> Option<Self> {
        let exit = open_column(plans)?;
        let named = plans.iter().find(|c| c.target == Some("name"))?;
        let shown = SampleColumn::new(&named.label, named.target);
        let mut rows = sheet.rows.iter().filter(|row| row.index > header_row);
        rows.find_map(|row| {
            let text = read_date(row.text(exit.column), two_digit_year_base);
            let date = parse_import_date_checked(&text).ok()?;
            Some(Self {
                column: exit.column,
                label: exit.label.clone(),
                name: shown.sample(&row.text(named.column))?,
                date,
                day_before: date.previous_day()?,
            })
        })
    }

    /// What the preview says of it. `shown`: the response only; the person is never stored with the run.
    pub(super) fn report(&self, answer: Option<ExitDay>, shown: bool) -> Value {
        let mut report = json!({ "label": self.label, "answer": answer });
        if shown {
            report["column"] = column_letter(self.column).into();
            report["name"] = json!(self.name);
            report["date"] = self.date.to_string().into();
            report["day_before"] = self.day_before.to_string().into();
        }
        report
    }
}
