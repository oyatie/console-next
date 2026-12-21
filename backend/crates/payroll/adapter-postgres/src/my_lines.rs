// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[derive(Debug, Clone, Serialize)]
pub struct MyPayrollLinePage {
    pub items: Vec<MyPayrollLine>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

/// Read own readiness after the caller's Cedar decision in this transaction.
pub async fn list_my_lines_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    employee_id: Uuid,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<MyPayrollLinePage, PgPayrollError> {
    let limit = limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let offset = offset.unwrap_or(0).max(0);
    let total: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM payroll_draft_lines WHERE employee_id = $1")
            .bind(employee_id)
            .fetch_one(tx.as_mut())
            .await?;

    // Readiness projection: hours + *_source_present. Never SELECT *_won.
    let rows = sqlx::query(
        r#"
            SELECT r.id AS run_id, r.period_start, r.period_end, r.status AS run_status,
                   l.calculation_status,
                   COALESCE(l.work_days_exact, l.work_days)::float8 AS work_days,
                   COALESCE(ROUND(l.regular_minutes / 60.0, 2), l.regular_hours)::float8 AS regular_hours,
                   COALESCE(ROUND(l.overtime_minutes / 60.0, 2), l.overtime_hours)::float8 AS overtime_hours,
                   COALESCE(ROUND(l.night_minutes / 60.0, 2), l.night_hours)::float8 AS night_hours,
                   COALESCE(ROUND(l.holiday_minutes / 60.0, 2), l.holiday_hours)::float8 AS holiday_hours,
                   l.regular_minutes, l.overtime_minutes, l.night_minutes, l.holiday_minutes,
                   COALESCE(l.leave_used_exact, l.leave_used)::float8 AS leave_used,
                   COALESCE(l.leave_remaining_exact, l.leave_remaining)::float8 AS leave_remaining,
                   l.gross_pay_source_present, l.net_pay_source_present
            FROM payroll_draft_lines l
            JOIN payroll_draft_runs r ON r.id = l.run_id
            WHERE l.employee_id = $1
            ORDER BY r.period_start DESC, r.period_end DESC, l.id DESC
            LIMIT $2 OFFSET $3
            "#,
    )
    .bind(employee_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(tx.as_mut())
    .await?;
    let items = rows
        .iter()
        .map(my_line_from_row)
        .collect::<Result<Vec<_>, PgPayrollError>>()?;

    Ok(MyPayrollLinePage {
        items,
        total,
        limit,
        offset,
    })
}
