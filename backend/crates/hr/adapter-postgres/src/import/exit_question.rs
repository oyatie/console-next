// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a file is asked about each exit column that is not our form's own: whether it holds the
//! last working day, the day after it, or no exit, by the date of one of its people.

use console_hr_domain::import::detect::ColumnPlan;
use console_hr_domain::import::exit_day::{ExitColumn, ExitColumns, said_date, says_last_day};
use console_hr_domain::import::grid::{GridSheet, column_letter};
use console_hr_domain::import::samples::SampleColumn;
use serde_json::{Value, json};
use time::Date;

use crate::import::sheet_canonical::Targets;

/// The exit columns of a sheet, each with its question if there is one.
#[derive(Default)]
pub(super) struct ExitQuestions(pub(super) Vec<(ExitColumn, Option<Asked>)>);

/// Asked about, by the first person with a date in the column; by nobody if its cells hold none.
pub(super) struct Asked {
    person: Option<(String, Date, Date)>,
    /// The rows with a date here and nothing in the sheet's other exit columns: whom a wrong answer
    /// changes without a contradiction. 0 with no other column.
    alone: usize,
}

impl ExitQuestions {
    /// A column of our form's own heading, or with nothing under its heading, is not asked about.
    pub(super) fn of(
        sheet: &GridSheet,
        header_row: u32,
        plans: &[ColumnPlan],
        exits: &ExitColumns,
        two_digit_year_base: Option<Date>,
    ) -> Self {
        let today = crate::clock::today_kst();
        let named = plans.iter().find(|c| c.target == Some("name"));
        let question = |exit: &ExitColumn| {
            let read = |row, column| Targets(plans).exit(row, column, two_digit_year_base);
            let rows = sheet.rows.iter().filter(|row| row.index > header_row);
            let filled: Vec<_> = rows
                .filter_map(|row| Some((row, read(row, exit.column)?.1)))
                .collect();
            if filled.is_empty() || says_last_day(&exit.label) {
                return None;
            }
            let others = || exits.0.iter().filter(|other| other.column != exit.column);
            let alone = |row| others().all(|other| read(row, other.column).is_none());
            let mut dated =
                (filled.iter()).filter_map(|(row, text)| Some((*row, said_date(text, today)?)));
            Some(Asked {
                alone: match others().count() {
                    0 => 0,
                    _ => dated.clone().filter(|(row, _)| alone(row)).count(),
                },
                person: dated.find_map(|(row, date)| {
                    let name = SampleColumn::new(&named?.label, named?.target)
                        .sample(&row.text(named?.column))?;
                    Some((name, date, date.previous_day()?))
                }),
            })
        };
        Self(
            (exits.0.iter())
                .map(|exit| (exit.clone(), question(exit)))
                .collect(),
        )
    }

    /// Whether a column still waits for its answer.
    pub(super) fn open(&self) -> bool {
        (self.0.iter()).any(|(exit, asked)| asked.is_some() && exit.day.is_none())
    }

    /// The columns as the preview reports them. `shown`: with the person each is asked about by,
    /// who is never stored with the run.
    pub(super) fn report(&self, shown: bool) -> Value {
        let column = |(exit, asked): &(ExitColumn, Option<Asked>)| {
            let mut column = json!({
                "column": column_letter(exit.column), "label": exit.label, "day": exit.day,
            });
            if let Some(asked) = asked.as_ref().filter(|_| shown) {
                let person = asked.person.as_ref();
                column["asked"] = json!({
                    "name": person.map(|(name, ..)| name),
                    "date": person.map(|(_, date, _)| date.to_string()),
                    "day_before": person.map(|(.., before)| before.to_string()),
                    "alone": asked.alone,
                });
            }
            column
        };
        self.0.iter().map(column).collect()
    }
}
