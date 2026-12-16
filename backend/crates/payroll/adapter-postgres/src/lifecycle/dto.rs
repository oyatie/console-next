// SPDX-License-Identifier: LicenseRef-Proprietary
use serde::Serialize;
use time::OffsetDateTime;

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
