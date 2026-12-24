// SPDX-License-Identifier: LicenseRef-Proprietary
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::super::{LifecycleError, RunHead, json_internal, overtime_holds};

pub(super) async fn lock_calculation_lines(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Vec<sqlx::postgres::PgRow>, sqlx::Error> {
    sqlx::query(
        "SELECT l.id, employee_id, employee_display_name, gross_pay_source_present, \
                nts_tax_row_status, \
                ROUND(COALESCE(l.overtime_minutes::numeric, l.overtime_hours * 60) / 6)::bigint AS overtime_tenths, \
                COALESCE(l.overtime_minutes, ROUND(l.overtime_hours * 60)::bigint) AS overtime_minutes, \
                (COALESCE(l.overtime_minutes::numeric, l.overtime_hours * 60, 0) > 0 OR COALESCE(l.notices ? 'SOURCE_TIME_UNREADABLE:overtime_hours', false) OR EXISTS (SELECT 1 FROM payroll_run_exceptions x WHERE x.line_id = l.id AND x.kind = 'OVERTIME_ALLOWANCE' AND x.detail->>'overtime_hours' IS NOT NULL)) AS overtime_review, \
                source_data_import_row_ids, \
                coalesce(l.employer_assessment_entity_id=l.legal_entity_id AND l.employer_assessment_workplace_id=l.workplace_id \
                  AND l.employer_assessment_month=coalesce(r.attribution_month,date_trunc('month',r.period_end)::date),false) AS matches_insurance, \
                (SELECT w.figures FROM payroll_wage_sources w WHERE w.org_id=l.org_id \
                 AND w.run_id=l.run_id AND w.employee_id=l.employee_id ORDER BY revision DESC LIMIT 1) AS wage_source \
         FROM payroll_draft_lines l JOIN payroll_draft_runs r ON r.id=l.run_id AND r.org_id=l.org_id WHERE l.run_id = $1 AND calculation_status <> 'VOID' \
         ORDER BY employee_company, employee_display_name, id FOR UPDATE",
    )
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await
}

/// Employee premiums are assessed on the period end and employer premiums on the attribution
/// month; a run whose two fall in different years would mix two years' rates.
pub(super) fn refuse_year_split(run: &RunHead) -> Result<(), LifecycleError> {
    if let Some(month) = run.attribution_month.as_deref()
        && !month.starts_with(&format!("{}-", run.period_end.year()))
    {
        return Err(LifecycleError::AssessmentYearSplit {
            period_end: run.period_end,
            attribution_month: month.to_owned(),
        });
    }
    Ok(())
}

pub(super) fn format_tenths_hours(tenths: i64) -> String {
    let whole = tenths / 10;
    let frac = (tenths % 10).abs();
    format!("{whole}.{frac} h")
}

pub(super) fn tenths_json_number(tenths: Option<i64>) -> Value {
    let Some(tenths) = tenths else {
        return Value::Null;
    };
    let sign = if tenths < 0 { "-" } else { "" };
    let abs = tenths.unsigned_abs();
    let raw = format!("{sign}{}.{}", abs / 10, abs % 10);
    serde_json::from_str(&raw).unwrap_or(Value::Null)
}

/// Raises the line's overtime review, or opens it again when the hours it was decided on, or the
/// need to itemize them, changed. The previous release recorded the line's hours alone: where they
/// are still the line's, the exact time is filled in first, so that its absence alone opens nothing.
pub(super) async fn record_overtime_exception_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    line_id: Uuid,
    employee_id: Option<Uuid>,
    display_name: &str,
    overtime_tenths: Option<i64>,
    overtime_minutes: Option<i64>,
    flat_overtime: bool,
) -> Result<i64, LifecycleError> {
    let summary = match overtime_tenths.filter(|&tenths| tenths > 0) {
        Some(tenths) => format!(
            "{} ({})",
            overtime_holds::REVIEW_SUMMARY_KO,
            format_tenths_hours(tenths)
        ),
        None => overtime_holds::REVIEW_SUMMARY_KO.to_string(),
    };
    let hours = json!({
        "overtime_hours": tenths_json_number(overtime_tenths),
        "overtime_tenths": overtime_tenths,
        "overtime_minutes": overtime_minutes,
    });
    sqlx::query(
        "UPDATE payroll_run_exceptions e SET detail = e.detail || $2, updated_at = now() \
         FROM payroll_draft_lines l \
         WHERE e.line_id = $1 AND l.id = e.line_id AND e.kind = 'OVERTIME_ALLOWANCE' \
           AND e.detail ? 'overtime_hours' AND NOT e.detail ? 'overtime_minutes' \
           AND (e.detail->>'overtime_hours')::numeric IS NOT DISTINCT FROM l.overtime_hours",
    )
    .bind(line_id)
    .bind(&hours)
    .execute(tx.as_mut())
    .await?;
    let inserted = sqlx::query(
        "INSERT INTO payroll_run_exceptions AS e \
         (org_id, run_id, line_id, employee_id, employee_display_name, kind, severity, \
          amount_delta_won, summary_ko, detail, linked_refs) \
         SELECT l.org_id, l.run_id, l.id, l.employee_id, l.employee_display_name, \
                'OVERTIME_ALLOWANCE', 'warn', NULL, $2, $3 || jsonb_build_object('requires_itemization', $5::boolean), $4 \
         FROM payroll_draft_lines l WHERE l.id = $1 \
         ON CONFLICT (org_id, run_id, line_id, kind) WHERE line_id IS NOT NULL \
         DO UPDATE SET detail = e.detail || excluded.detail, summary_ko = excluded.summary_ko, status = 'OPEN', \
           resolved_at = NULL, resolved_by = NULL, resolved_reason = NULL, updated_at = now() \
         WHERE e.detail->'overtime_minutes' IS DISTINCT FROM excluded.detail->'overtime_minutes' \
            OR e.detail->'overtime_tenths' IS DISTINCT FROM excluded.detail->'overtime_tenths' \
            OR COALESCE(e.detail->>'requires_itemization', 'false') <> excluded.detail->>'requires_itemization'",
    )
    .bind(line_id)
    .bind(summary)
    .bind(&hours)
    .bind(json!([
        { "kind": "payroll_line", "code": display_name, "id": line_id },
        { "kind": "employee", "code": display_name, "id": employee_id },
    ]))
    .bind(flat_overtime)
    .execute(tx.as_mut())
    .await?;
    Ok(i64::try_from(inserted.rows_affected()).unwrap_or(0))
}

/// Raises the exceptions of the run itself: someone a paid settlement keeps off it though their
/// exit was withdrawn, and what the group's previous run held. A hold of a line that left that run comes only
/// with its person: on a run without them nobody could act on it.
pub(super) async fn raise_run_exceptions_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<i64, LifecycleError> {
    let reviews = crate::roster::review_withdrawn_exits_in_tx(tx, run_id).await?;
    let carried = sqlx::query(concat!(
        r"WITH previous AS (
            SELECT p.id FROM payroll_draft_runs r JOIN payroll_draft_runs p
              ON p.org_id = r.org_id AND p.period_end < r.period_start
             AND p.pay_group_id IS NOT DISTINCT FROM r.pay_group_id
             AND p.kind IS NOT DISTINCT FROM r.kind
             AND (r.pay_group_id IS NOT NULL OR p.source_label = r.source_label)
            WHERE r.id = $1 ORDER BY p.period_end DESC, p.created_at DESC, p.id DESC LIMIT 1
        )
        INSERT INTO payroll_run_exceptions
            (org_id, run_id, employee_id, employee_display_name, kind, severity,
             amount_delta_won, summary_ko, detail, linked_refs, carried_from_run_id)
        SELECT e.org_id, $1, e.employee_id, e.employee_display_name, e.kind, e.severity,
               e.amount_delta_won, e.summary_ko,
               e.detail || jsonb_build_object('carried_from_exception_id', e.id), e.linked_refs, e.run_id
        FROM payroll_run_exceptions e JOIN previous ON previous.id = e.run_id
        WHERE e.status = 'HELD' AND (",
        crate::lifecycle::of_a_line_on_the_run!(),
        r" OR EXISTS (SELECT 1 FROM payroll_draft_lines l
              WHERE l.run_id = $1 AND l.employee_id = e.employee_id AND l.calculation_status <> 'VOID'))
          AND NOT EXISTS (
            SELECT 1 FROM payroll_run_exceptions x WHERE x.run_id = $1 AND x.carried_from_run_id = e.run_id
              AND (x.detail->>'carried_from_exception_id' = e.id::text
                   OR (NOT x.detail ? 'carried_from_exception_id' AND x.kind = e.kind
                       AND x.employee_id IS NOT DISTINCT FROM e.employee_id))
        )",
    ))
    .bind(run_id)
    .execute(tx.as_mut())
    .await?;
    Ok(i64::try_from(reviews + carried.rows_affected()).unwrap_or(0))
}

/// A line starts blocked when a month was closed again without its person: none of their time
/// in it is closed.
pub(super) fn attendance_blockers(unheld: &[Uuid], line: Uuid) -> Vec<String> {
    if unheld.contains(&line) {
        vec!["ATTENDANCE_NOT_CLOSED".to_owned()]
    } else {
        Vec::new()
    }
}

pub(super) async fn write_line_blockers(
    tx: &mut Transaction<'_, Postgres>,
    line_id: Uuid,
    blockers: &[String],
) -> Result<(), LifecycleError> {
    sqlx::query(
        "UPDATE payroll_draft_lines SET calculation_status = 'BLOCKED_LEGAL_GATE', \
         blockers = $2, updated_at = now() WHERE id = $1",
    )
    .bind(line_id)
    .bind(serde_json::to_value(blockers).map_err(json_internal)?)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_overtime_tenths_without_floats() {
        assert_eq!(format_tenths_hours(0), "0.0 h");
        assert_eq!(format_tenths_hours(25), "2.5 h");
        assert_eq!(format_tenths_hours(120), "12.0 h");
        assert_eq!(tenths_json_number(Some(25)), json!(2.5));
        assert_eq!(tenths_json_number(None), Value::Null);
    }
}
