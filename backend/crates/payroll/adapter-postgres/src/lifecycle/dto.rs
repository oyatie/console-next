// SPDX-License-Identifier: LicenseRef-Proprietary
use serde::Serialize;
use time::OffsetDateTime;

use super::{ConfirmAll, PayrollException};

#[derive(Debug, Clone)]
pub struct CalculationOutcome {
    pub version: i32,
    pub calculated_lines: i64,
    pub blocked_lines: i64,
    pub exceptions_created: i64,
    /// The lines a changed close took out of the run, put back or left without its days.
    pub attendance: crate::roster::ChangedAttendance,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunCalcSummary {
    pub version: i32,
    #[serde(with = "console_kernel_core::timestamp")]
    pub calculated_at: OffsetDateTime,
    pub calculated_lines: i64,
    pub blocked_lines: i64,
    /// Whether an approved professional validation record covers this
    /// calculation. Informational; no payroll action waits on it.
    pub payable: bool,
    pub kernel_rate_table: String,
    /// `None` unless EVERY line of the run calculated — never a partial sum
    /// presented as a total.
    pub total_gross_won: Option<i64>,
    pub total_deductions_won: Option<i64>,
    pub total_net_won: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExceptionPage {
    pub items: Vec<PayrollException>,
    /// Of the whole run, not this page alone.
    pub confirm_all: Vec<ConfirmAll>,
    pub total: i64,
    pub open: i64,
    pub limit: i64,
    pub offset: i64,
}
