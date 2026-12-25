// SPDX-License-Identifier: LicenseRef-Proprietary
use console_platform_db::DbError;
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::{LinesCalcSummary, PayrollLineDeduction, PayrollLineSummary, RunDetailFilter};
use crate::PgPayrollError;

pub(super) fn escape_like(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// The count and the figures of the lines the filter keeps, from one statement so they never disagree.
pub(super) async fn filtered_totals_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    filter: &RunDetailFilter<'_>,
    search_pattern: Option<&str>,
) -> Result<(i64, LinesCalcSummary), PgPayrollError> {
    let row = sqlx::query(
        r#"
        SELECT COUNT(*)::bigint AS lines_total, COUNT(c.id)::bigint AS calculated_lines,
               SUM(c.gross_won)::bigint AS gross, SUM(c.total_deductions_won)::bigint AS deductions,
               SUM(c.net_won)::bigint AS net
        FROM payroll_draft_lines l
        LEFT JOIN payroll_current_line_calculations c
          ON (c.org_id,c.run_id,c.line_id)=(l.org_id,l.run_id,l.id)
        -- The account on file now, as the bank file reads it: the line's own flag froze with the
        -- roster, and a change the employee reported pays nothing until it is entered again.
        CROSS JOIN LATERAL (
            SELECT EXISTS (SELECT 1 FROM employee_bank_accounts b
                            WHERE b.org_id = l.org_id AND b.employee_id = l.employee_id
                              AND b.reported_at IS NULL) AS on_file
        ) acct
        LEFT JOIN employees e ON e.org_id = l.org_id AND e.id = l.employee_id
        LEFT JOIN LATERAL (
            SELECT r.attributes
            FROM org_unit_revisions r
            WHERE r.org_id = e.org_id AND r.org_unit_id = e.org_unit_id
            ORDER BY r.version DESC
            LIMIT 1
        ) ou ON e.org_unit_id IS NOT NULL
        LEFT JOIN job_titles jt ON jt.org_id = e.org_id AND jt.id = e.job_title_id
        WHERE l.run_id = $1 AND l.calculation_status <> 'VOID'
          AND ($2::bool = FALSE OR NOT acct.on_file)
          AND (
              $3::bool = FALSE
              OR NOT acct.on_file
              OR l.calculation_status = 'BLOCKED_LEGAL_GATE'
              OR (jsonb_typeof(l.blockers) = 'array' AND jsonb_array_length(l.blockers) > 0)
              OR EXISTS (
                  SELECT 1 FROM payroll_run_exceptions ex
                  WHERE ex.org_id = l.org_id AND ex.run_id = l.run_id
                    AND ex.status IN ('OPEN', 'HELD')
                    AND ex.detail->'unlisted_days' IS DISTINCT FROM '[]'::jsonb
                    AND (ex.line_id = l.id OR (ex.line_id IS NULL AND ex.employee_id = l.employee_id))
              )
          )
          AND ($5::uuid IS NULL OR l.legal_entity_id = $5)
          AND ($6::uuid IS NULL OR l.workplace_id = $6)
          AND ($7::jsonb IS NULL OR l.id IN (
            SELECT line_id FROM payroll_register_lines($1,$7)
          ))
          AND (
              $4::text IS NULL
              OR l.employee_display_name ILIKE '%' || $4 || '%' ESCAPE '\'
              OR COALESCE(e.employee_number, '') ILIKE '%' || $4 || '%' ESCAPE '\'
              OR COALESCE(NULLIF(ou.attributes->>'name', ''), NULLIF(e.org_unit, ''), '') ILIKE '%' || $4 || '%' ESCAPE '\'
              OR COALESCE(NULLIF(jt.label, ''), NULLIF(e.position, ''), '') ILIKE '%' || $4 || '%' ESCAPE '\'
          )
        "#,
    )
    .bind(run_id)
    .bind(filter.missing_bank_only)
    .bind(filter.attention_only)
    .bind(search_pattern)
    .bind(filter.legal_entity_id)
    .bind(filter.workplace_id)
    .bind(filter.scope.map(sqlx::types::Json))
    .fetch_one(tx.as_mut())
    .await?;
    let lines_total: i64 = row.try_get("lines_total")?;
    let calculated_lines: i64 = row.try_get("calculated_lines")?;
    let total = |sum: &str| -> Result<Option<i64>, sqlx::Error> {
        let sum: Option<i64> = row.try_get(sum)?;
        Ok(sum.filter(|_| calculated_lines == lines_total))
    };
    let figures = LinesCalcSummary {
        calculated_lines,
        blocked_lines: lines_total - calculated_lines,
        total_gross_won: total("gross")?,
        total_deductions_won: total("deductions")?,
        total_net_won: total("net")?,
    };
    Ok((lines_total, figures))
}

pub(super) async fn fetch_filtered_lines_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    lines_limit: i64,
    lines_offset: i64,
    filter: &RunDetailFilter<'_>,
    search_pattern: Option<&str>,
) -> Result<Vec<PayrollLineSummary>, PgPayrollError> {
    let line_rows = sqlx::query(
        r#"
        SELECT l.id, l.employee_id, e.employee_number, l.legal_entity_id, l.workplace_id, c.employer_contributions, l.employee_display_name, l.employee_company,
               COALESCE(NULLIF(ou.attributes->>'name', ''), NULLIF(e.org_unit, '')) AS org_unit,
               COALESCE(NULLIF(jt.label, ''), NULLIF(e.position, '')) AS position,
               COALESCE(l.work_days_exact, l.work_days)::float8 AS work_days,
               COALESCE(l.paid_holiday_days_exact, l.paid_holiday_days)::float8 AS paid_holiday_days,
               COALESCE(ROUND(l.regular_minutes / 60.0, 2), l.regular_hours)::float8 AS regular_hours,
               COALESCE(ROUND(l.overtime_minutes / 60.0, 2), l.overtime_hours)::float8 AS overtime_hours,
               COALESCE(ROUND(l.night_minutes / 60.0, 2), l.night_hours)::float8 AS night_hours,
               COALESCE(ROUND(l.holiday_minutes / 60.0, 2), l.holiday_hours)::float8 AS holiday_hours,
               l.regular_minutes, l.overtime_minutes, l.night_minutes, l.holiday_minutes,
               COALESCE(l.time_source, 'IMPORT') AS time_source,
               COALESCE(l.leave_used_exact, l.leave_used)::float8 AS leave_used,
               COALESCE(l.leave_remaining_exact, l.leave_remaining)::float8 AS leave_remaining,
               l.gross_pay_source_present, l.net_pay_source_present,
               acct.on_file AS bank_account_registered,
               l.nts_tax_row_status, l.calculation_status, l.blockers, COALESCE(l.notices, '[]'::jsonb) AS notices,
               c.version AS calculation_version, w.revision AS wage_source_revision, w.source_ref AS wage_source_ref, COALESCE(w.reconciled,false) AS overtime_reconciled,
               c.base_pay_won,
               c.overtime_pay_won,
               c.meal_allowance_won,
               plc.retro_adjustment_won,
               NULLIF(plc.wage_source_kind, 'IMPORT') AS wage_source_kind,
               COALESCE(plc.provisional_rate_codes, '{}'::text[]) AS provisional_rate_codes,
               c.taxable_won,
               c.gross_won,
               c.deductions,
               c.total_deductions_won,
               c.net_won,
               c.tax_table_version
        FROM payroll_draft_lines l
        -- The account on file now, as the bank file reads it: the line's own flag froze with the
        -- roster, and a change the employee reported pays nothing until it is entered again.
        CROSS JOIN LATERAL (
            SELECT EXISTS (SELECT 1 FROM employee_bank_accounts b
                            WHERE b.org_id = l.org_id AND b.employee_id = l.employee_id
                              AND b.reported_at IS NULL) AS on_file
        ) acct
        LEFT JOIN employees e ON e.org_id = l.org_id AND e.id = l.employee_id
        LEFT JOIN LATERAL (
            SELECT revision, source_ref, figures ? 'reconciliation' AS reconciled FROM payroll_wage_sources w WHERE w.org_id=l.org_id
                AND w.run_id=l.run_id AND w.employee_id=l.employee_id ORDER BY revision DESC LIMIT 1
        ) w ON true
        LEFT JOIN LATERAL (
            SELECT r.attributes
            FROM org_unit_revisions r
            WHERE r.org_id = e.org_id AND r.org_unit_id = e.org_unit_id
            ORDER BY r.version DESC
            LIMIT 1
        ) ou ON e.org_unit_id IS NOT NULL
        LEFT JOIN job_titles jt ON jt.org_id = e.org_id AND jt.id = e.job_title_id
        LEFT JOIN payroll_current_line_calculations c
          ON (c.org_id,c.run_id,c.line_id)=(l.org_id,l.run_id,l.id)
        LEFT JOIN payroll_line_calculations plc ON plc.id = c.id
        WHERE l.run_id = $1 AND l.calculation_status <> 'VOID'
          AND ($4::bool = FALSE OR NOT acct.on_file)
          AND (
              $5::bool = FALSE
              OR NOT acct.on_file
              OR l.calculation_status = 'BLOCKED_LEGAL_GATE'
              OR (jsonb_typeof(l.blockers) = 'array' AND jsonb_array_length(l.blockers) > 0)
              OR EXISTS (
                  SELECT 1 FROM payroll_run_exceptions ex
                  WHERE ex.org_id = l.org_id AND ex.run_id = l.run_id
                    AND ex.status IN ('OPEN', 'HELD')
                    AND ex.detail->'unlisted_days' IS DISTINCT FROM '[]'::jsonb
                    AND (ex.line_id = l.id OR (ex.line_id IS NULL AND ex.employee_id = l.employee_id))
              )
          )
          AND ($7::uuid IS NULL OR l.legal_entity_id = $7)
          AND ($8::uuid IS NULL OR l.workplace_id = $8)
          AND ($9::jsonb IS NULL OR l.id IN (
            SELECT line_id FROM payroll_register_lines($1,$9)
          ))
          AND (
              $6::text IS NULL
              OR l.employee_display_name ILIKE '%' || $6 || '%' ESCAPE '\'
              OR COALESCE(e.employee_number, '') ILIKE '%' || $6 || '%' ESCAPE '\'
              OR COALESCE(NULLIF(ou.attributes->>'name', ''), NULLIF(e.org_unit, ''), '') ILIKE '%' || $6 || '%' ESCAPE '\'
              OR COALESCE(NULLIF(jt.label, ''), NULLIF(e.position, ''), '') ILIKE '%' || $6 || '%' ESCAPE '\'
          )
        ORDER BY l.employee_company, l.employee_display_name, l.id
        LIMIT $2 OFFSET $3
        "#,
    )
    .bind(run_id)
    .bind(lines_limit)
    .bind(lines_offset)
    .bind(filter.missing_bank_only)
    .bind(filter.attention_only)
    .bind(search_pattern)
    .bind(filter.legal_entity_id)
    .bind(filter.workplace_id)
    .bind(filter.scope.map(sqlx::types::Json))
    .fetch_all(tx.as_mut())
    .await?;
    let mut lines = line_rows
        .iter()
        .map(line_summary_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    super::earnings::attach_in_tx(tx, run_id, &mut lines).await?;
    Ok(lines)
}

pub(crate) async fn fetch_run_row(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Option<sqlx::postgres::PgRow>, PgPayrollError> {
    Ok(sqlx::query(
        r#"
        SELECT r.id, r.org_id, g.legal_entity_id, r.pay_group_id, r.kind,
               to_char(r.attribution_month, 'YYYY-MM') AS attribution_month,
               r.pay_date, r.period_start, r.period_end,
               r.variable_period_start, r.variable_period_end, r.attendance_cutoff_date,
               r.source_label, r.status, r.calculation_enabled, r.created_by,
               r.approved_by, r.approved_at, r.close_receipt, r.submitted_by,
               r.submitted_at, r.decided_by, r.decided_at, r.decision_reason,
               r.approval_ref, r.created_at, r.updated_at, r.legal_basis, r.source_summary
        FROM payroll_draft_runs r
        LEFT JOIN pay_groups g ON g.org_id=r.org_id AND g.id=r.pay_group_id
        WHERE r.id = $1
        "#,
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?)
}

pub(super) fn line_summary_from_row(
    row: &sqlx::postgres::PgRow,
) -> Result<PayrollLineSummary, PgPayrollError> {
    let raw_deductions: Option<Value> = row.try_get("deductions")?;
    let deductions = raw_deductions
        .map(serde_json::from_value::<Vec<PayrollLineDeduction>>)
        .transpose()
        .map_err(DbError::Serialize)?;
    let provisional_rate_codes: Vec<String> = row.try_get("provisional_rate_codes")?;
    let retro_adjustment_won: Option<i64> = row
        .try_get::<Option<i64>, _>("retro_adjustment_won")?
        .filter(|&v| v != 0);
    Ok(PayrollLineSummary {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        employee_number: row.try_get("employee_number")?,
        legal_entity_id: row.try_get("legal_entity_id")?,
        workplace_id: row.try_get("workplace_id")?,
        employer_contributions: row.try_get("employer_contributions")?,
        employee_display_name: row.try_get("employee_display_name")?,
        employee_company: row.try_get("employee_company")?,
        org_unit: row.try_get("org_unit")?,
        position: row.try_get("position")?,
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
        time_source: row.try_get("time_source")?,
        leave_used: row.try_get("leave_used")?,
        leave_remaining: row.try_get("leave_remaining")?,
        gross_pay_source_present: row.try_get("gross_pay_source_present")?,
        net_pay_source_present: row.try_get("net_pay_source_present")?,
        bank_account_registered: row.try_get("bank_account_registered")?,
        nts_tax_row_status: row.try_get("nts_tax_row_status")?,
        calculation_status: row.try_get("calculation_status")?,
        blockers: row.try_get("blockers")?,
        notices: row.try_get("notices")?,
        calculation_version: row.try_get("calculation_version")?,
        wage_source_revision: row.try_get("wage_source_revision")?,
        wage_source_ref: row.try_get("wage_source_ref")?,
        overtime_reconciled: row.try_get("overtime_reconciled")?,
        base_pay_won: row.try_get("base_pay_won")?,
        overtime_pay_won: row.try_get("overtime_pay_won")?,
        meal_allowance_won: row.try_get("meal_allowance_won")?,
        earning_items: None,
        retro_adjustment_won,
        wage_source_kind: row.try_get("wage_source_kind")?,
        provisional: !provisional_rate_codes.is_empty(),
        provisional_rate_codes,
        taxable_won: row.try_get("taxable_won")?,
        gross_won: row.try_get("gross_won")?,
        deductions,
        total_deductions_won: row.try_get("total_deductions_won")?,
        net_won: row.try_get("net_won")?,
        tax_table_version: row.try_get("tax_table_version")?,
    })
}
