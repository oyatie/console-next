// SPDX-License-Identifier: LicenseRef-Proprietary
//! A professionally signed payroll case the release gate re-executes.
use time::Date;

use crate::{LineCalculationInput, build_line_calculation_for_assessment};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoldenPayrollCase {
    pub case_id: String,
    pub rate_table_version: String,
    pub professionally_validated: bool,
    /// The case's own declared kernel inputs, embedded WHOLE rather than
    /// copied field-by-field: [`crate::build_line_calculation`] consumes exactly this
    /// type, so when the kernel's input vocabulary moves, every golden-case
    /// construction site fails to COMPILE and must be re-signed. A copied
    /// field set would rot silently while still reading green.
    pub inputs: LineCalculationInput,
    pub expected_total_employee_deductions_won: i64,
    /// The month end whose premiums the case rates, as a run rates them on its
    /// period end. Records signed before it was kept leave it out: the pay date.
    pub assessment_date: Option<Date>,
}

impl GoldenPayrollCase {
    /// Whether this signed case stands for a run assessed on `period_end`: it
    /// names that date, or names none and its total is the same there.
    #[must_use]
    pub fn holds_for_assessment(&self, period_end: Date) -> bool {
        self.assessment_date.is_none_or(|date| date == period_end)
            && build_line_calculation_for_assessment(self.inputs.clone(), period_end).is_ok_and(
                |computed| {
                    computed.total_employee_deductions_won
                        == self.expected_total_employee_deductions_won
                },
            )
    }
}
