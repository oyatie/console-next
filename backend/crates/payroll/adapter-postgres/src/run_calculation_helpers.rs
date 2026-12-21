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
                ROUND(overtime_hours * 10)::bigint AS overtime_tenths, \
                ROUND(overtime_hours * 60)::bigint AS overtime_minutes, \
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
    let inserted = sqlx::query(
        "INSERT INTO payroll_run_exceptions \
         (org_id, run_id, line_id, employee_id, employee_display_name, kind, severity, \
          amount_delta_won, summary_ko, detail, linked_refs) \
         SELECT l.org_id, l.run_id, l.id, l.employee_id, l.employee_display_name, \
                'OVERTIME_ALLOWANCE', 'warn', NULL, $2, $3, $4 \
         FROM payroll_draft_lines l WHERE l.id = $1 \
         ON CONFLICT (org_id, run_id, line_id, kind) WHERE line_id IS NOT NULL \
         DO UPDATE SET detail=payroll_run_exceptions.detail || excluded.detail,status='OPEN', \
         resolved_at=NULL,resolved_by=NULL,resolved_reason=NULL,updated_at=now() \
         WHERE payroll_run_exceptions.detail->>'requires_itemization' IS DISTINCT FROM excluded.detail->>'requires_itemization'",
    )
    .bind(line_id)
    .bind(summary)
    .bind(json!({
        "overtime_hours": tenths_json_number(overtime_tenths),
        "overtime_tenths": overtime_tenths,
        "overtime_minutes": overtime_minutes,
        "requires_itemization": flat_overtime,
    }))
    .bind(json!([
        { "kind": "payroll_line", "code": display_name, "id": line_id },
        { "kind": "employee", "code": display_name, "id": employee_id },
    ]))
    .execute(tx.as_mut())
    .await?;
    Ok(i64::try_from(inserted.rows_affected()).unwrap_or(0))
}

pub(super) async fn carry_held_exceptions_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<i64, LifecycleError> {
    let carried = sqlx::query(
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
        WHERE e.status = 'HELD' AND NOT EXISTS (
            SELECT 1 FROM payroll_run_exceptions x WHERE x.run_id = $1 AND x.carried_from_run_id = e.run_id
              AND (x.detail->>'carried_from_exception_id' = e.id::text
                   OR (NOT x.detail ? 'carried_from_exception_id' AND x.kind = e.kind
                       AND x.employee_id IS NOT DISTINCT FROM e.employee_id))
        )",
    )
    .bind(run_id)
    .execute(tx.as_mut())
    .await?;
    Ok(i64::try_from(carried.rows_affected()).unwrap_or(0))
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
