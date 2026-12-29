// SPDX-License-Identifier: LicenseRef-Proprietary
use console_payroll_domain::KR_RATE_TABLE_VERSION;
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use time::Date;
use uuid::Uuid;

use super::{LifecycleError, RunCalcSummary};

#[path = "labels.rs"]
mod labels;
pub use labels::calculation_labels_in_tx;

/// One deliverable line for payslip issuance: the latest stored calculation
/// joined to the employee's linked user account and draft-line attendance.
#[derive(Debug, Clone)]
pub struct IssuanceLine {
    pub line_id: Uuid,
    pub employee_id: Uuid,
    pub employee_number: Option<String>,
    pub employee_display_name: String,
    pub employee_company: String,
    pub org_unit: Option<String>,
    pub position: Option<String>,
    /// The date the unit and title were resolved for: the period end the calculation stored,
    /// or the issue date for a calculation an earlier release wrote, read at issue.
    pub labels_as_of: Date,
    pub recipient_user_id: Uuid,
    pub version: i32,
    pub earning_items: Option<Vec<console_payroll_domain::earnings::StatementItem>>,
    pub base_pay_won: Option<i64>,
    pub overtime_pay_won: Option<i64>,
    pub meal_allowance_won: Option<i64>,
    pub retro_adjustment_won: Option<i64>,
    pub taxable_won: Option<i64>,
    pub gross_won: i64,
    pub deductions: Value,
    pub total_deductions_won: i64,
    pub net_won: i64,
    pub tax_table_version: String,
    /// Deduction codes computed from a provisional statutory row.
    pub provisional_rate_codes: Vec<String>,
    pub work_days: Option<f64>,
    pub paid_holiday_days: Option<f64>,
    pub regular_hours: Option<f64>,
    pub overtime_hours: Option<f64>,
    pub night_hours: Option<f64>,
    pub holiday_hours: Option<f64>,
    /// Exact time in whole minutes; the `*_hours` fields are kept for older readers.
    pub regular_minutes: Option<i64>,
    pub overtime_minutes: Option<i64>,
    pub night_minutes: Option<i64>,
    pub holiday_minutes: Option<i64>,
    pub leave_used: Option<f64>,
    pub leave_remaining: Option<f64>,
    /// Whether a salary account is on file at issue, as the register and the bank file read it.
    pub bank_account_registered: bool,
}

#[derive(Debug, Clone)]
pub struct RunHead {
    pub id: Uuid,
    pub org_id: Uuid,
    pub pay_group_id: Option<Uuid>,
    pub attribution_month: Option<String>,
    pub period_start: Date,
    pub period_end: Date,
    pub variable_period_end: Option<Date>,
    pub pay_date: Option<Date>,
    pub source_label: String,
    pub status: String,
    pub created_by: Option<Uuid>,
    pub submitted_by: Option<Uuid>,
    pub close_receipt: Option<Value>,
    pub legal_basis: Value,
}

pub(super) async fn run_head(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    for_update: bool,
) -> Result<Option<RunHead>, LifecycleError> {
    let sql_locked = "SELECT id, org_id, pay_group_id, to_char(attribution_month, 'YYYY-MM') AS attribution_month, \
         period_start, period_end, variable_period_end, pay_date, source_label, status, \
         created_by, submitted_by, close_receipt, legal_basis FROM payroll_draft_runs WHERE id = $1 FOR UPDATE";
    let sql_plain = "SELECT id, org_id, pay_group_id, to_char(attribution_month, 'YYYY-MM') AS attribution_month, \
         period_start, period_end, variable_period_end, pay_date, source_label, status, \
         created_by, submitted_by, close_receipt, legal_basis FROM payroll_draft_runs WHERE id = $1";
    let row = sqlx::query(if for_update { sql_locked } else { sql_plain })
        .bind(run_id)
        .fetch_optional(tx.as_mut())
        .await?;
    row.map(|row| {
        Ok(RunHead {
            id: row.try_get("id")?,
            org_id: row.try_get("org_id")?,
            pay_group_id: row.try_get("pay_group_id")?,
            attribution_month: row.try_get("attribution_month")?,
            period_start: row.try_get("period_start")?,
            period_end: row.try_get("period_end")?,
            variable_period_end: row.try_get("variable_period_end")?,
            pay_date: row.try_get("pay_date")?,
            source_label: row.try_get("source_label")?,
            status: row.try_get("status")?,
            created_by: row.try_get("created_by")?,
            submitted_by: row.try_get("submitted_by")?,
            close_receipt: row.try_get("close_receipt")?,
            legal_basis: row.try_get("legal_basis")?,
        })
    })
    .transpose()
}

pub(super) fn invalid_state(action: &str, status: &str) -> LifecycleError {
    LifecycleError::InvalidState(format!("cannot {action} a run in status {status}"))
}

/// Aggregate of the latest calculation version for a run, or `None` if the
/// run was never calculated.
pub async fn latest_calc_summary_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    lines_total: i64,
) -> Result<Option<RunCalcSummary>, LifecycleError> {
    register_calc_summary_in_tx(tx, run_id, lines_total, None).await
}

pub(crate) async fn register_calc_summary_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    lines_total: i64,
    scope: Option<&crate::RegisterScope>,
) -> Result<Option<RunCalcSummary>, LifecycleError> {
    let row = sqlx::query(concat!(
        "SELECT c.version, MAX(c.created_at) AS calculated_at, COUNT(*)::BIGINT AS calculated_lines, \
                BOOL_AND(c.payable) AS payable, SUM(c.gross_won)::BIGINT AS gross_sum, \
                SUM(c.total_deductions_won)::BIGINT AS deductions_sum, \
                SUM(c.net_won)::BIGINT AS net_sum \
         FROM payroll_draft_lines l JOIN ",
        calculation_in_force!("$1"),
        " WHERE l.run_id = $1 \
         AND ($2::jsonb IS NULL OR l.id IN (
           SELECT line_id FROM payroll_register_lines($1,$2)
         ))
         GROUP BY c.version",
    ))
    .bind(run_id)
    .bind(scope.map(sqlx::types::Json))
    .fetch_optional(tx.as_mut())
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let payable = scope.is_none()
        && super::professional_release::status::qualified(tx, run_id, row.try_get("version")?)
            .await?;
    let calculated_lines: i64 = row.try_get("calculated_lines")?;
    let all_calculated = calculated_lines == lines_total;
    let gross_sum: Option<i64> = row.try_get("gross_sum")?;
    let deductions_sum: Option<i64> = row.try_get("deductions_sum")?;
    let net_sum: Option<i64> = row.try_get("net_sum")?;
    Ok(Some(RunCalcSummary {
        version: row.try_get("version")?,
        calculated_at: row.try_get("calculated_at")?,
        calculated_lines,
        blocked_lines: (lines_total - calculated_lines).max(0),
        payable: scope.is_none()
            && all_calculated
            && (payable || row.try_get::<bool, _>("payable")?),
        kernel_rate_table: KR_RATE_TABLE_VERSION.to_owned(),
        total_gross_won: if all_calculated { gross_sum } else { None },
        total_deductions_won: if all_calculated { deductions_sum } else { None },
        total_net_won: if all_calculated { net_sum } else { None },
    }))
}

/// Collect undelivered latest calculations with linked user accounts for a PAID
/// or ISSUED run. Unlinked employees, and lines the bank file left unpaid, are skipped (and surfaced in
/// `PayslipDeliverySummary::unlinked_employees` and `unpaid_held`);
/// an empty deliverable set is refused with [`LifecycleError::NoDeliverablePayslips`].
pub async fn load_payslip_issuance_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<(RunHead, Vec<IssuanceLine>), LifecycleError> {
    let Some(run) = run_head(tx, run_id, true).await? else {
        return Err(LifecycleError::NotFound);
    };
    if run.status != "PAID" && run.status != "ISSUED" {
        return Err(invalid_state("issue payslips for", &run.status));
    }
    // A run staged from an import has no kind.
    let settlement: bool = sqlx::query_scalar(
        "SELECT COALESCE(kind = 'EXIT_SETTLEMENT', false) FROM payroll_draft_runs WHERE id = $1",
    )
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;
    // Severance and final pay are settled on their own statement, never as a wage statement.
    if settlement {
        return Err(LifecycleError::InvalidState(
            "an exit settlement run issues no payslip".to_owned(),
        ));
    }
    let held: Vec<Uuid> = super::recipients::unpaid_payslip_recipients_in_tx(tx, run_id)
        .await?
        .into_iter()
        .map(|unpaid| unpaid.line_id)
        .collect();
    let rows = sqlx::query(concat!(
        "SELECT c.line_id, c.version, \
                c.base_pay_won, c.overtime_pay_won, c.meal_allowance_won, c.taxable_won, \
                c.gross_won, c.deductions, c.total_deductions_won, c.net_won, c.tax_table_version, \
                c.provisional_rate_codes, c.retro_adjustment_won, c.earning_items, \
                l.employee_id, e.employee_number, l.employee_display_name, l.employee_company, \
                CASE WHEN c.labels_as_of IS NULL THEN COALESCE(NULLIF(ou.attributes->>'name', ''), NULLIF(e.org_unit, '')) \
                     ELSE c.org_unit_label END AS org_unit, \
                CASE WHEN c.labels_as_of IS NULL THEN COALESCE(NULLIF(jt.label, ''), NULLIF(e.position, '')) \
                     ELSE c.position_label END AS position, \
                COALESCE(c.labels_as_of, entity_today()) AS labels_as_of, \
                COALESCE(l.work_days_exact, l.work_days)::float8 AS work_days, COALESCE(l.paid_holiday_days_exact, l.paid_holiday_days)::float8 AS paid_holiday_days, \
                COALESCE(ROUND(l.regular_minutes / 60.0, 2), l.regular_hours)::float8 AS regular_hours, COALESCE(ROUND(l.overtime_minutes / 60.0, 2), l.overtime_hours)::float8 AS overtime_hours, \
                COALESCE(ROUND(l.night_minutes / 60.0, 2), l.night_hours)::float8 AS night_hours, COALESCE(ROUND(l.holiday_minutes / 60.0, 2), l.holiday_hours)::float8 AS holiday_hours, \
                l.regular_minutes, l.overtime_minutes, l.night_minutes, l.holiday_minutes, \
                COALESCE(l.leave_used_exact, l.leave_used)::float8 AS leave_used, COALESCE(l.leave_remaining_exact, l.leave_remaining)::float8 AS leave_remaining, \
                EXISTS (SELECT 1 FROM employee_bank_accounts b WHERE b.org_id = l.org_id AND b.employee_id = l.employee_id \
                          AND b.reported_at IS NULL) AS bank_account_registered, u.id AS recipient_user_id \
         FROM payroll_draft_lines l JOIN ",
        calculation_in_force!("$1"),
        " JOIN users u ON u.org_id = l.org_id AND u.employee_id = l.employee_id \
         LEFT JOIN employees e ON e.org_id = l.org_id AND e.id = l.employee_id \
         LEFT JOIN LATERAL ( \
             SELECT r.attributes FROM org_unit_revisions r \
             WHERE r.org_id = e.org_id AND r.org_unit_id = e.org_unit_id \
             ORDER BY r.version DESC LIMIT 1 \
         ) ou ON e.org_unit_id IS NOT NULL \
         LEFT JOIN job_titles jt ON jt.org_id = e.org_id AND jt.id = e.job_title_id \
         WHERE l.run_id = $1 AND l.id <> ALL($2) \
           AND l.id NOT IN (SELECT d.line_id FROM payroll_payslip_deliveries d WHERE d.run_id = $1) \
         ORDER BY c.line_id",
    ))
    .bind(run_id)
    .bind(&held)
    .fetch_all(tx.as_mut())
    .await?;
    let lines =
        rows.iter()
            .map(|row| {
                Ok(IssuanceLine {
                    line_id: row.try_get("line_id")?,
                    employee_id: row.try_get::<Option<Uuid>, _>("employee_id")?.ok_or_else(
                        || LifecycleError::Validation("issuance line lost its employee".to_owned()),
                    )?,
                    employee_number: row.try_get("employee_number")?,
                    employee_display_name: row.try_get("employee_display_name")?,
                    employee_company: row.try_get("employee_company")?,
                    org_unit: row.try_get("org_unit")?,
                    position: row.try_get("position")?,
                    labels_as_of: row.try_get("labels_as_of")?,
                    recipient_user_id: row.try_get("recipient_user_id")?,
                    version: row.try_get("version")?,
                    earning_items: row
                        .try_get::<Option<
                            sqlx::types::Json<Vec<console_payroll_domain::earnings::StatementItem>>,
                        >, _>("earning_items")?
                        .map(|items| items.0),
                    base_pay_won: row.try_get("base_pay_won")?,
                    overtime_pay_won: row.try_get("overtime_pay_won")?,
                    meal_allowance_won: row.try_get("meal_allowance_won")?,
                    retro_adjustment_won: row.try_get("retro_adjustment_won")?,
                    taxable_won: row.try_get("taxable_won")?,
                    gross_won: row.try_get("gross_won")?,
                    deductions: row.try_get("deductions")?,
                    total_deductions_won: row.try_get("total_deductions_won")?,
                    net_won: row.try_get("net_won")?,
                    tax_table_version: row.try_get("tax_table_version")?,
                    provisional_rate_codes: row.try_get("provisional_rate_codes")?,
                    work_days: row.try_get("work_days")?,
                    paid_holiday_days: row.try_get("paid_holiday_days")?,
                    regular_hours: row.try_get("regular_hours")?,
                    overtime_hours: row.try_get("overtime_hours")?,
                    night_hours: row.try_get("night_hours")?,
                    holiday_hours: row.try_get("holiday_hours")?,
                    regular_minutes: row.try_get("regular_minutes")?,
                    overtime_minutes: row.try_get("overtime_minutes")?,
                    night_minutes: row.try_get("night_minutes")?,
                    holiday_minutes: row.try_get("holiday_minutes")?,
                    leave_used: row.try_get("leave_used")?,
                    leave_remaining: row.try_get("leave_remaining")?,
                    bank_account_registered: row.try_get("bank_account_registered")?,
                })
            })
            .collect::<Result<Vec<_>, LifecycleError>>()?;
    for line in &lines {
        if let Some(items) = &line.earning_items
            && !line.retro_adjustment_won.is_some_and(|retro| {
                console_payroll_domain::earnings::StatementItem::matches_calculation(
                    items,
                    line.base_pay_won,
                    line.overtime_pay_won,
                    line.meal_allowance_won,
                    retro,
                    line.gross_won,
                )
            })
        {
            return Err(LifecycleError::Validation(
                "reconcile earning items against the calculated revision before issuance".into(),
            ));
        }
    }
    if lines.is_empty() {
        return Err(LifecycleError::NoDeliverablePayslips);
    }
    Ok((run, lines))
}
