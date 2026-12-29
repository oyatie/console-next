// SPDX-License-Identifier: LicenseRef-Proprietary
//! A staged row's canonical fields, each read from the column its target is
//! mapped to (a registration-number-shaped cell is never read as text).

use console_hr_domain::import::cells::read_two_digit_year;
use console_hr_domain::import::detect::ColumnPlan;
use console_hr_domain::import::exit_day::{EXIT_DATE, ExitColumns};
use console_hr_domain::import::facts::FACT_TARGETS;
use console_hr_domain::import::grid::GridRow;
use console_hr_domain::import::normalize::employee_number;
use console_hr_domain::import::rrn::is_rrn_value;
use console_hr_domain::import::sex::sex_of_text;

use crate::import::canonical::normalized_decimal_text;
use crate::import::parsed::EmployeeCanonicalFields;
use crate::import::sheet_identity::ExtractedIdentity;

pub(super) struct Targets<'a>(pub(super) &'a [ColumnPlan]);

impl Targets<'_> {
    pub(super) fn column(&self, target: &str) -> Option<u32> {
        self.0
            .iter()
            .find(|c| c.target == Some(target))
            .map(|c| c.column)
    }

    pub(super) fn text(&self, row: &GridRow, target: &str) -> Option<String> {
        let text = row.text(self.column(target)?);
        (!text.is_empty() && !is_rrn_value(&text)).then_some(text)
    }

    /// The text under an exit column, and the date it is read as: a two-digit year as its day.
    pub(super) fn exit(
        &self,
        row: &GridRow,
        column: u32,
        base: Option<time::Date>,
    ) -> Option<(String, String)> {
        let mut exits = self.0.iter().filter(|c| c.target == Some(EXIT_DATE));
        exits.find(|c| c.column == column)?;
        let text = row.text(column);
        (!text.is_empty() && !is_rrn_value(&text)).then(|| (text.clone(), read_date(text, base)))
    }

    /// Every column of `target` (a list target may have several), joined by line breaks; a
    /// note gathered from several columns names each column, so its text keeps its meaning.
    fn texts(&self, row: &GridRow, target: &str) -> Option<String> {
        let cells: Vec<(&str, String)> = (self.0.iter())
            .filter(|c| c.target == Some(target))
            .map(|c| (c.label.as_str(), row.text(c.column)))
            .filter(|(_, text)| !text.is_empty() && !is_rrn_value(text))
            .collect();
        let labelled = target == "register_note" && cells.len() > 1;
        let lines: Vec<String> = (cells.into_iter())
            .map(|(label, text)| {
                if labelled {
                    format!("{label}: {text}")
                } else {
                    text
                }
            })
            .collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }
}

/// The targets read as decimals (leave balances; days and hours of the period).
pub(super) const DECIMAL_TARGETS: [&str; 8] = [
    "leave_accrued",
    "leave_used",
    "leave_remaining",
    "work_days",
    "regular_hours",
    "overtime_hours",
    "night_hours",
    "holiday_hours",
];

/// The targets whose two-digit years are read against the base date (`date` below).
pub(super) const YEAR_READ: [&str; 2] = ["hire_date", "exit_date"];

/// A date cell as read: a two-digit year against `base` as its four-digit day, else as written.
pub(super) fn read_date(text: String, base: Option<time::Date>) -> String {
    base.and_then(|base| read_two_digit_year(&text, base))
        .map_or(text, |day| day.to_string())
}

/// How a sheet's hire and exit dates are read: the base date of two-digit years, and its exit
/// columns.
pub type DatesRead<'a> = (Option<time::Date>, &'a ExitColumns);

pub(super) fn canonical(
    row: &GridRow,
    t: &Targets<'_>,
    id: ExtractedIdentity,
    (two_digit_year_base, exit_date): (Option<time::Date>, Option<String>),
) -> EmployeeCanonicalFields {
    let text = |target: &str| t.text(row, target);
    let decimal = |target: &str| text(target).and_then(|v| normalized_decimal_text(&v));
    EmployeeCanonicalFields {
        place_targets_split: true,
        company_brn: text("company_brn"),
        employee_number: text("employee_number").and_then(|v| employee_number(&v)),
        org_unit: text("org_unit"),
        job: text("job"),
        position: text("position"),
        workplace: text("workplace"),
        worksite_name: text("worksite_name"),
        worksite_address: text("worksite_address"),
        crew: text("crew"),
        hire_date: text("hire_date").map(|v| read_date(v, two_digit_year_base)),
        employment_status: if exit_date.is_some() {
            "EXITED"
        } else {
            "ACTIVE"
        }
        .to_owned(),
        exit_date,
        birth_date: text("birth_date"),
        // Intentional policy: derive sex from the 7th digit (odd = MALE, even = FEMALE) when omitted.
        sex: text("sex")
            .as_deref()
            .and_then(sex_of_text)
            .or(id.rrn_sex.as_deref())
            .map(str::to_owned),
        contract_end_date: text("contract_end_date"),
        probation_end_date: text("probation_end_date"),
        employment_type: text("employment_type"),
        leave_accrued: decimal("leave_accrued"),
        leave_used: decimal("leave_used"),
        leave_remaining: decimal("leave_remaining"),
        work_days: decimal("work_days"),
        regular_hours: decimal("regular_hours"),
        overtime_hours: decimal("overtime_hours"),
        night_hours: decimal("night_hours"),
        holiday_hours: decimal("holiday_hours"),
        status: text("employment_status"),
        leave_start_date: text("leave_start_date"),
        leave_type: text("leave_type"),
        leave_return_date: text("leave_return_date"),
        id_type: id.id_type_stored,
        inferred_id_type: id.inferred_id_type,
        rrn_validation_error: id.rrn_validation_error,
        facts: FACT_TARGETS
            .iter()
            .filter_map(|target| Some(((*target).to_owned(), t.texts(row, target)?)))
            .collect(),
    }
}
