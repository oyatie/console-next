// SPDX-License-Identifier: LicenseRef-Proprietary
//! LSA Art. 48 wage ledger data loader (zero-float integer minutes and won).
//! Gated to closed/paid runs and masks birth dates by default.

use serde::Serialize;
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use time::Date;
use uuid::Uuid;

use super::ledger_deductions::{LedgerDeductions, itemize_ledger_deductions};
use crate::lifecycle::LifecycleError;

#[derive(Debug, Clone, Serialize)]
pub struct WageLedgerRow {
    pub line_id: Uuid,
    pub employee_id: Option<Uuid>,
    pub employee_number: Option<String>,
    pub employee_name: String,
    pub birth_date_or_masked_id: Option<String>,
    pub hire_date: Option<String>,
    pub department: Option<String>,
    pub position: Option<String>,
    /// Days worked, in hundredths rounded half up; `work_days_micro` is exact.
    pub work_days_hundredths: Option<i64>,
    /// Days worked in millionths of a day, exact.
    pub work_days_micro: Option<i64>,
    pub regular_minutes: Option<i64>,
    pub overtime_minutes: Option<i64>,
    pub night_minutes: Option<i64>,
    pub holiday_minutes: Option<i64>,
    pub base_pay_won: Option<i64>,
    pub overtime_pay_won: Option<i64>,
    pub meal_allowance_won: Option<i64>,
    pub retro_adjustment_won: Option<i64>,
    pub other_allowance_won: Option<i64>,
    pub taxable_won: Option<i64>,
    pub gross_won: Option<i64>,
    #[serde(flatten)]
    pub deductions: LedgerDeductions,
    pub total_deductions_won: Option<i64>,
    pub net_won: Option<i64>,
    pub calculation_status: String,
    pub calculation_basis: String,
    pub wage_source_kind: Option<String>,
    pub tax_table_version: Option<String>,
    /// Read from the stored calculation, so a later rate confirmation never
    /// clears the mark on a line that was computed provisionally.
    pub provisional: bool,
    pub provisional_rate_codes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WageLedgerReport {
    pub run_id: Uuid,
    pub attribution_month: Option<String>,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: Option<String>,
    pub run_status: String,
    pub statutory_basis: String,
    pub employee_count: usize,
    pub total_gross_won: i64,
    pub total_deductions_won: i64,
    pub total_net_won: i64,
    pub rows: Vec<WageLedgerRow>,
}

/// Masks a raw `YYYY-MM-DD` birth date or identifier to `YYYY-**-**` so
/// exported wage ledgers never disclose full DOB or RRN by default.
#[must_use]
pub fn mask_birth_date(raw: Option<String>) -> Option<String> {
    let trimmed = raw?.trim().to_owned();
    if trimmed.is_empty() {
        return None;
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() == 10 && bytes[4] == b'-' && bytes[7] == b'-' {
        return Some(format!("{}-**-**", &trimmed[..4]));
    }
    if let Some((prefix, _)) = trimmed.split_once('-')
        && prefix.len() >= 4
    {
        return Some(format!("{prefix}-*******"));
    }
    let visible: String = trimmed.chars().take(4).collect();
    Some(format!("{visible}****"))
}

/// Computes `other_allowance_won` in `i128` while failing closed if itemized
/// components exceed `gross_won`.
pub fn compute_other_allowance_won(
    gross_won: Option<i64>,
    base_pay_won: Option<i64>,
    overtime_pay_won: Option<i64>,
    meal_allowance_won: Option<i64>,
    retro_adjustment_won: Option<i64>,
) -> Result<Option<i64>, LifecycleError> {
    let Some(gross) = gross_won else {
        return Ok(None);
    };
    if base_pay_won.is_none() && overtime_pay_won.is_none() && meal_allowance_won.is_none() {
        return Ok(None);
    }
    let itemized_sum = i128::from(base_pay_won.unwrap_or(0))
        + i128::from(overtime_pay_won.unwrap_or(0))
        + i128::from(meal_allowance_won.unwrap_or(0))
        + i128::from(retro_adjustment_won.unwrap_or(0));
    let rem = i128::from(gross) - itemized_sum;
    if rem < 0 {
        return Err(LifecycleError::InvalidState(
            "wage ledger itemized components exceed gross pay".into(),
        ));
    }
    let other = i64::try_from(rem)
        .map_err(|_| LifecycleError::InvalidState("wage ledger other allowance overflow".into()))?;
    Ok(Some(other))
}

pub async fn load_wage_ledger_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<WageLedgerReport, LifecycleError> {
    let run = sqlx::query(
        r#"
        SELECT id, to_char(attribution_month, 'YYYY-MM') AS attribution_month,
               period_start, period_end, pay_date, status
        FROM payroll_draft_runs
        WHERE id = $1
        "#,
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?
    .ok_or(LifecycleError::NotFound)?;

    let run_status: String = run.try_get("status")?;
    if !super::EXPORTABLE_STATUSES.contains(&run_status.as_str()) {
        return Err(LifecycleError::InvalidState(format!(
            "wage ledger export requires an APPROVED or later run (current status: {run_status})"
        )));
    }
    let period_start: Date = run.try_get("period_start")?;
    let period_end: Date = run.try_get("period_end")?;
    let pay_date: Option<Date> = run.try_get("pay_date")?;
    let attribution_month: Option<String> = run.try_get("attribution_month")?;

    let rows = sqlx::query(
        r#"
        SELECT l.id AS line_id, l.employee_id, e.employee_number,
               l.employee_display_name AS employee_name,
               console_employee_facts(l.org_id, l.employee_id)->>'birth_date' AS birth_date,
               COALESCE(e.hire_on::text, NULLIF(e.hire_date, '')) AS hire_date,
               COALESCE(NULLIF(ou.attributes->>'name', ''), NULLIF(e.org_unit, '')) AS department,
               COALESCE(NULLIF(jt.label, ''), NULLIF(e.position, ''), NULLIF(e.job, '')) AS position,
               ROUND(COALESCE(l.work_days_exact, l.work_days) * 100)::bigint AS work_days_hundredths,
               (COALESCE(l.work_days_exact, l.work_days) * 1000000)::bigint AS work_days_micro,
               COALESCE(l.regular_minutes, ROUND(l.regular_hours * 60)::bigint) AS regular_minutes,
               COALESCE(l.overtime_minutes, ROUND(l.overtime_hours * 60)::bigint) AS overtime_minutes,
               COALESCE(l.night_minutes, ROUND(l.night_hours * 60)::bigint) AS night_minutes,
               COALESCE(l.holiday_minutes, ROUND(l.holiday_hours * 60)::bigint) AS holiday_minutes,
               l.calculation_status,
               c.base_pay_won, c.overtime_pay_won, c.meal_allowance_won,
               plc.retro_adjustment_won, NULLIF(plc.wage_source_kind, 'IMPORT') AS wage_source_kind,
               COALESCE(plc.provisional_rate_codes, '{}'::text[]) AS provisional_rate_codes,
               c.taxable_won, c.gross_won, c.deductions,
               c.total_deductions_won, c.net_won, c.tax_table_version
        FROM payroll_draft_lines l
        LEFT JOIN employees e ON e.org_id = l.org_id AND e.id = l.employee_id
        LEFT JOIN LATERAL (
            SELECT r.attributes
            FROM org_unit_revisions r
            WHERE r.org_id = e.org_id AND r.org_unit_id = e.org_unit_id
            ORDER BY r.version DESC
            LIMIT 1
        ) ou ON e.org_unit_id IS NOT NULL
        LEFT JOIN job_titles jt ON jt.org_id = e.org_id AND jt.id = e.job_title_id
        LEFT JOIN payroll_current_line_calculations c
          ON (c.org_id, c.run_id, c.line_id) = (l.org_id, l.run_id, l.id)
        LEFT JOIN payroll_line_calculations plc ON plc.id = c.id
        WHERE l.run_id = $1 AND l.calculation_status <> 'VOID'
        ORDER BY l.employee_company, l.employee_display_name, l.id
        "#,
    )
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?;

    let mut total_gross = 0i128;
    let mut total_deductions = 0i128;
    let mut total_net = 0i128;
    let mut ledger_rows = Vec::with_capacity(rows.len());

    for row in &rows {
        let base_pay_won: Option<i64> = row.try_get("base_pay_won")?;
        let overtime_pay_won: Option<i64> = row.try_get("overtime_pay_won")?;
        let meal_allowance_won: Option<i64> = row.try_get("meal_allowance_won")?;
        let retro_adjustment_won: Option<i64> = row
            .try_get::<Option<i64>, _>("retro_adjustment_won")?
            .filter(|&v| v != 0);
        let gross_won: Option<i64> = row.try_get("gross_won")?;
        let total_deductions_won: Option<i64> = row.try_get("total_deductions_won")?;
        let net_won: Option<i64> = row.try_get("net_won")?;
        let deductions: Option<Value> = row.try_get("deductions")?;
        let tax_table_version: Option<String> = row.try_get("tax_table_version")?;
        let wage_source_kind: Option<String> = row.try_get("wage_source_kind")?;

        let other_allowance_won = compute_other_allowance_won(
            gross_won,
            base_pay_won,
            overtime_pay_won,
            meal_allowance_won,
            retro_adjustment_won,
        )?;

        if let Some(g) = gross_won {
            total_gross += i128::from(g);
        }
        if let Some(d) = total_deductions_won {
            total_deductions += i128::from(d);
        }
        if let Some(n) = net_won {
            total_net += i128::from(n);
        }

        let provisional_rate_codes: Vec<String> = row.try_get("provisional_rate_codes")?;
        let basis_parts = [
            wage_source_kind.as_deref().map(|k| format!("source={k}")),
            tax_table_version
                .as_deref()
                .map(|v| format!("tax_table={v}")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("; ");
        let calculation_basis = if basis_parts.is_empty() {
            format!("period={period_start}..{period_end}")
        } else {
            format!("period={period_start}..{period_end}; {basis_parts}")
        };

        ledger_rows.push(WageLedgerRow {
            line_id: row.try_get("line_id")?,
            employee_id: row.try_get("employee_id")?,
            employee_number: row.try_get("employee_number")?,
            employee_name: row.try_get("employee_name")?,
            birth_date_or_masked_id: mask_birth_date(row.try_get("birth_date")?),
            hire_date: row.try_get("hire_date")?,
            department: row.try_get("department")?,
            position: row.try_get("position")?,
            work_days_hundredths: row.try_get("work_days_hundredths")?,
            work_days_micro: row.try_get("work_days_micro")?,
            regular_minutes: row.try_get("regular_minutes")?,
            overtime_minutes: row.try_get("overtime_minutes")?,
            night_minutes: row.try_get("night_minutes")?,
            holiday_minutes: row.try_get("holiday_minutes")?,
            base_pay_won,
            overtime_pay_won,
            meal_allowance_won,
            retro_adjustment_won,
            other_allowance_won,
            taxable_won: row.try_get("taxable_won")?,
            gross_won,
            deductions: itemize_ledger_deductions(deductions.as_ref(), total_deductions_won)?,
            total_deductions_won,
            net_won,
            calculation_status: row.try_get("calculation_status")?,
            calculation_basis,
            wage_source_kind,
            tax_table_version,
            provisional: !provisional_rate_codes.is_empty(),
            provisional_rate_codes,
        });
    }

    Ok(WageLedgerReport {
        run_id,
        attribution_month,
        period_start: period_start.to_string(),
        period_end: period_end.to_string(),
        pay_date: pay_date.map(|d| d.to_string()),
        run_status,
        statutory_basis: "Labor Standards Act Art. 48 / Enforcement Decree Art. 27".to_owned(),
        employee_count: ledger_rows.len(),
        total_gross_won: i64::try_from(total_gross)
            .map_err(|_| LifecycleError::InvalidState("wage ledger total gross overflow".into()))?,
        total_deductions_won: i64::try_from(total_deductions).map_err(|_| {
            LifecycleError::InvalidState("wage ledger total deductions overflow".into())
        })?,
        total_net_won: i64::try_from(total_net)
            .map_err(|_| LifecycleError::InvalidState("wage ledger total net overflow".into()))?,
        rows: ledger_rows,
    })
}
