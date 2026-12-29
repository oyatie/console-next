// SPDX-License-Identifier: LicenseRef-Proprietary
use serde::Serialize;
use serde_json::Value;
use sqlx::{Row, postgres::PgRow};
use time::OffsetDateTime;
use uuid::Uuid;

use super::LifecycleError;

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
pub struct PayrollException {
    pub id: Uuid,
    pub run_id: Uuid,
    pub line_id: Option<Uuid>,
    pub employee_id: Option<Uuid>,
    pub employee_display_name: String,
    pub kind: String,
    pub severity: String,
    pub amount_delta_won: Option<i64>,
    /// What the line's last calculation names for overtime: `Some(None)` where it names none. Absent for another
    /// question, and before the line is calculated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overtime_pay_won: Option<Option<i64>>,
    pub summary_ko: String,
    pub detail: Value,
    pub linked_refs: Value,
    pub status: String,
    pub resolved_by: Option<Uuid>,
    pub resolved_by_name: Option<String>,
    #[serde(with = "console_kernel_core::timestamp::option")]
    pub resolved_at: Option<OffsetDateTime>,
    pub resolved_reason: Option<String>,
    pub carried_from_run_id: Option<Uuid>,
    #[serde(with = "console_kernel_core::timestamp")]
    pub created_at: OffsetDateTime,
}

pub(super) fn exception_from_row(row: &PgRow) -> Result<PayrollException, LifecycleError> {
    Ok(PayrollException {
        id: row.try_get("id")?,
        run_id: row.try_get("run_id")?,
        line_id: row.try_get("line_id")?,
        employee_id: row.try_get("employee_id")?,
        employee_display_name: row.try_get("employee_display_name")?,
        kind: row.try_get("kind")?,
        severity: row.try_get("severity")?,
        amount_delta_won: row.try_get("amount_delta_won")?,
        overtime_pay_won: None,
        summary_ko: row.try_get("summary_ko")?,
        detail: row.try_get("detail")?,
        linked_refs: row.try_get("linked_refs")?,
        status: row.try_get("status")?,
        resolved_by: row.try_get("resolved_by")?,
        resolved_by_name: row.try_get("resolved_by_name")?,
        resolved_at: row.try_get("resolved_at")?,
        resolved_reason: row.try_get("resolved_reason")?,
        carried_from_run_id: row.try_get("carried_from_run_id")?,
        created_at: row.try_get("created_at")?,
    })
}
