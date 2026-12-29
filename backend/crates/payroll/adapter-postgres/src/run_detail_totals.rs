// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the lines a register shows add up to.
use serde::Serialize;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::{PgPayrollError, RunDetailFilter};

/// Totals are `None` unless every one of the lines calculated, as in `RunCalcSummary`.
#[derive(Debug, Clone, Serialize)]
pub struct LinesCalcSummary {
    pub calculated_lines: i64,
    pub blocked_lines: i64,
    pub total_gross_won: Option<i64>,
    pub total_deductions_won: Option<i64>,
    pub total_net_won: Option<i64>,
}

/// The count and the figures of the lines the filter keeps, from one statement so they never disagree.
pub(in super::super) async fn filtered_totals_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    filter: &RunDetailFilter<'_>,
    search_pattern: Option<&str>,
) -> Result<(i64, LinesCalcSummary), PgPayrollError> {
    let row = sqlx::query(concat!(
        r#"
        SELECT COUNT(*)::bigint AS lines_total, COUNT(c.id)::bigint AS calculated_lines,
               SUM(c.gross_won)::bigint AS gross, SUM(c.total_deductions_won)::bigint AS deductions,
               SUM(c.net_won)::bigint AS net
        FROM payroll_draft_lines l
        LEFT JOIN "#,
        calculation_in_force!("$1"),
        r#"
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
              OR "#,
        line_in_question!("$1", "'OPEN', 'HELD'"),
        r#"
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
    ))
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
