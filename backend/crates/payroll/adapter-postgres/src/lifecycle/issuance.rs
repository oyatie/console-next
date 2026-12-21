// SPDX-License-Identifier: LicenseRef-Proprietary
use console_payroll_domain::KR_RATE_TABLE_VERSION;
use serde::Serialize;
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use time::Date;
use uuid::Uuid;

use super::{LifecycleError, RunCalcSummary};

/// A calculated payroll line whose employee currently has no linked user
/// account to receive an inbox payslip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnlinkedPayslipRecipient {
    pub line_id: Uuid,
    pub employee_id: Option<Uuid>,
    pub employee_display_name: String,
}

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
    pub leave_used: Option<f64>,
    pub leave_remaining: Option<f64>,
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
    let row = sqlx::query(
        "SELECT version, MAX(created_at) AS calculated_at, COUNT(*)::BIGINT AS calculated_lines, \
                BOOL_AND(payable) AS payable, SUM(gross_won)::BIGINT AS gross_sum, \
                SUM(total_deductions_won)::BIGINT AS deductions_sum, \
                SUM(net_won)::BIGINT AS net_sum \
         FROM payroll_current_line_calculations \
         WHERE run_id = $1 \
         AND ($2::jsonb IS NULL OR line_id IN (
           SELECT line_id FROM payroll_register_lines($1,$2)
         ))
         GROUP BY version",
    )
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

/// Lists calculated lines in `run_id` that have not yet been delivered and have
/// no linked user account.
pub(super) async fn unlinked_payslip_recipients_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Vec<UnlinkedPayslipRecipient>, LifecycleError> {
    let rows = sqlx::query(
        "SELECT DISTINCT ON (c.line_id) c.line_id, l.employee_id, l.employee_display_name \
         FROM payroll_current_line_calculations c \
         JOIN payroll_draft_lines l ON l.org_id = c.org_id AND l.id = c.line_id \
         LEFT JOIN users u ON u.org_id = l.org_id AND u.employee_id = l.employee_id \
         WHERE c.run_id = $1 \
           AND u.id IS NULL \
           AND NOT EXISTS ( \
               SELECT 1 FROM payroll_payslip_deliveries d \
               WHERE d.org_id = c.org_id AND d.run_id = c.run_id AND d.line_id = c.line_id \
           ) \
         ORDER BY c.line_id, c.version DESC",
    )
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?;
    rows.iter()
        .map(|row| {
            Ok(UnlinkedPayslipRecipient {
                line_id: row.try_get("line_id")?,
                employee_id: row.try_get("employee_id")?,
                employee_display_name: row.try_get("employee_display_name")?,
            })
        })
        .collect()
}

/// Collect undelivered latest calculations with linked user accounts for a PAID
/// or ISSUED run whose professional release gate validates. Unlinked employees
/// are skipped (and surfaced in `PayslipDeliverySummary::unlinked_employees`);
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
    super::professional_release::verify_release(tx, &run, true).await?;
    let rows = sqlx::query(
        "SELECT DISTINCT ON (c.line_id) c.line_id, c.version, \
                c.base_pay_won, c.overtime_pay_won, c.meal_allowance_won, c.taxable_won, \
                c.gross_won, c.deductions, c.total_deductions_won, c.net_won, c.tax_table_version, \
                c.provisional_rate_codes, plc.retro_adjustment_won, plc.earning_items, \
                l.employee_id, e.employee_number, l.employee_display_name, l.employee_company, \
                COALESCE(NULLIF(ou.attributes->>'name', ''), NULLIF(e.org_unit, '')) AS org_unit, \
                COALESCE(NULLIF(jt.label, ''), NULLIF(e.position, '')) AS position, \
                l.work_days::float8 AS work_days, l.paid_holiday_days::float8 AS paid_holiday_days, \
                l.regular_hours::float8 AS regular_hours, l.overtime_hours::float8 AS overtime_hours, \
                l.night_hours::float8 AS night_hours, l.holiday_hours::float8 AS holiday_hours, \
                l.leave_used::float8 AS leave_used, l.leave_remaining::float8 AS leave_remaining, \
                l.bank_account_registered, u.id AS recipient_user_id \
         FROM payroll_current_line_calculations c \
         LEFT JOIN payroll_line_calculations plc ON plc.id = c.id \
         JOIN payroll_draft_lines l ON l.org_id = c.org_id AND l.id = c.line_id \
         JOIN users u ON u.org_id = l.org_id AND u.employee_id = l.employee_id \
         LEFT JOIN employees e ON e.org_id = l.org_id AND e.id = l.employee_id \
         LEFT JOIN LATERAL ( \
             SELECT r.attributes FROM org_unit_revisions r \
             WHERE r.org_id = e.org_id AND r.org_unit_id = e.org_unit_id \
             ORDER BY r.version DESC LIMIT 1 \
         ) ou ON e.org_unit_id IS NOT NULL \
         LEFT JOIN job_titles jt ON jt.org_id = e.org_id AND jt.id = e.job_title_id \
         WHERE c.run_id = $1 \
           AND NOT EXISTS ( \
               SELECT 1 FROM payroll_payslip_deliveries d \
               WHERE d.org_id = c.org_id AND d.run_id = c.run_id AND d.line_id = c.line_id \
           ) \
         ORDER BY c.line_id, c.version DESC",
    )
    .bind(run_id)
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
