// SPDX-License-Identifier: LicenseRef-Proprietary
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use std::collections::HashMap;
use time::Date;
use uuid::Uuid;

use super::super::open_time::{more_open, open_days};
use super::super::{LifecycleError, LineCalculation, not_insured, overtime_holds};

pub(super) async fn lock_calculation_lines(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Vec<sqlx::postgres::PgRow>, sqlx::Error> {
    sqlx::query(concat!(
        "SELECT l.id, employee_id, employee_display_name, gross_pay_source_present, \
                nts_tax_row_status, \
                ROUND(COALESCE(l.overtime_minutes::numeric, l.overtime_hours * 60) / 6)::bigint AS overtime_tenths, \
                COALESCE(l.overtime_minutes, ROUND(l.overtime_hours * 60)::bigint) AS overtime_minutes, \
                (COALESCE(l.overtime_minutes::numeric, l.overtime_hours * 60, 0) > 0 OR COALESCE(l.notices ? 'SOURCE_TIME_UNREADABLE:overtime_hours', false) OR l.id IN (SELECT x.line_id FROM payroll_run_exceptions x WHERE x.run_id = $1 AND x.line_id IS NOT NULL AND x.kind = 'OVERTIME_ALLOWANCE' AND (x.detail->>'overtime_hours' IS NOT NULL OR x.detail->'requires_itemization' = 'true' OR (x.detail->>'overtime_open_minutes')::bigint > 0)) OR open.days <> '{}') AS overtime_review, \
                open.days AS overtime_open_days, \
                source_data_import_row_ids, \
                coalesce(l.employer_assessment_entity_id=l.legal_entity_id AND l.employer_assessment_workplace_id=l.workplace_id \
                  AND l.employer_assessment_month=date_trunc('month',r.period_end)::date,false) AS matches_insurance, \
                (SELECT w.figures FROM payroll_wage_sources w WHERE w.org_id=l.org_id \
                 AND w.run_id=l.run_id AND w.employee_id=l.employee_id ORDER BY revision DESC LIMIT 1) AS wage_source, \
                dated.* \
         FROM payroll_draft_lines l JOIN payroll_draft_runs r ON r.id=l.run_id AND r.org_id=l.org_id \
         CROSS JOIN LATERAL ",
        open_days!(),
        " open \
         CROSS JOIN LATERAL ",
        not_insured::said_by_the_dates!(),
        " dated WHERE l.run_id = $1 AND calculation_status <> 'VOID' \
         ORDER BY employee_company, employee_display_name, l.id FOR UPDATE OF l, r",
    ))
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await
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

/// A line's overtime review, as [`record_overtime_exceptions_in_tx`] stores it.
pub(super) fn overtime_review(
    line_id: Uuid,
    employee_id: Option<Uuid>,
    display_name: &str,
    overtime_tenths: Option<i64>,
    overtime_minutes: Option<i64>,
    open_days: Value,
    flat_overtime: bool,
) -> Value {
    let days = open_days.as_object().into_iter().flatten();
    let open_minutes: i64 = days.filter_map(|(_, minutes)| minutes.as_i64()).sum();
    let summary = match overtime_tenths.filter(|&tenths| tenths > 0) {
        Some(tenths) => format!(
            "{} ({})",
            overtime_holds::REVIEW_SUMMARY_KO,
            format_tenths_hours(tenths)
        ),
        None => overtime_holds::REVIEW_SUMMARY_KO.to_string(),
    };
    json!({
        "line_id": line_id,
        "summary": summary,
        "hours": {
            "overtime_hours": tenths_json_number(overtime_tenths),
            "overtime_tenths": overtime_tenths,
            "overtime_minutes": overtime_minutes,
            "overtime_open_minutes": open_minutes,
            "overtime_open_days": open_days,
        },
        "itemize": flat_overtime,
        "refs": [
            { "kind": "payroll_line", "code": display_name, "id": line_id },
            { "kind": "employee", "code": display_name, "id": employee_id },
        ],
    })
}

/// Raises the lines' overtime reviews, or opens again those whose hours they were decided on, or the
/// need to itemize them, changed, or on one of whose days more was closed without an approval than then.
/// The previous release recorded the line's hours alone: where they are still the line's, the exact
/// time is filled in first, so that its absence alone opens nothing. It never said how much
/// nobody had approved: any of that asks.
/// Returns how many it raises or opens again.
pub(super) async fn record_overtime_exceptions_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    reviews: &[Value],
) -> Result<i64, LifecycleError> {
    sqlx::query(
        "WITH untimed AS MATERIALIZED ( \
           SELECT id FROM payroll_run_exceptions WHERE run_id = $1 AND kind = 'OVERTIME_ALLOWANCE' \
             AND detail ? 'overtime_hours' AND NOT detail ? 'overtime_minutes') \
         UPDATE payroll_run_exceptions e SET detail = e.detail || (n.hours - '{overtime_open_minutes,overtime_open_days}'::text[]), updated_at = now() \
         FROM jsonb_to_recordset($2) AS n(line_id uuid, hours jsonb) \
         JOIN payroll_draft_lines l ON l.id = n.line_id \
         WHERE e.id IN (SELECT id FROM untimed) AND e.line_id = l.id \
           AND (e.detail->>'overtime_hours')::numeric IS NOT DISTINCT FROM l.overtime_hours",
    )
    .bind(run_id)
    .bind(sqlx::types::Json(reviews))
    .execute(tx.as_mut())
    .await?;
    let raised = sqlx::query(concat!(
        "INSERT INTO payroll_run_exceptions AS e \
         (org_id, run_id, line_id, employee_id, employee_display_name, kind, severity, \
          amount_delta_won, summary_ko, detail, linked_refs) \
         SELECT l.org_id, l.run_id, l.id, l.employee_id, l.employee_display_name, \
                'OVERTIME_ALLOWANCE', 'warn', NULL, n.summary, \
                n.hours || jsonb_build_object('requires_itemization', n.itemize), n.refs \
         FROM jsonb_to_recordset($1) AS n(line_id uuid, summary text, hours jsonb, itemize boolean, refs jsonb) \
         JOIN payroll_draft_lines l ON l.id = n.line_id \
         ON CONFLICT (org_id, run_id, line_id, kind) WHERE line_id IS NOT NULL \
         DO UPDATE SET detail = e.detail || excluded.detail, summary_ko = excluded.summary_ko, status = 'OPEN', \
           resolved_at = NULL, resolved_by = NULL, resolved_reason = NULL, updated_at = now() \
         WHERE e.detail->'overtime_minutes' IS DISTINCT FROM excluded.detail->'overtime_minutes' \
            OR e.detail->'overtime_tenths' IS DISTINCT FROM excluded.detail->'overtime_tenths' \
            OR COALESCE(e.detail->>'requires_itemization', 'false') <> excluded.detail->>'requires_itemization' OR ",
        more_open!("excluded.detail->'overtime_open_days'", "e.detail"),
    ))
    .bind(sqlx::types::Json(reviews))
    .execute(tx.as_mut())
    .await?;
    // Fewer without an approval ask nothing anew, but are shown. None left on a line without
    // overtime: a question that was about them alone is null and counts no more, however often the
    // run is calculated again.
    sqlx::query(
        "UPDATE payroll_run_exceptions e \
         SET detail = e.detail || jsonb_build_object('overtime_open_days', n.hours->'overtime_open_days', 'overtime_open_minutes', CASE \
           WHEN n.hours @> '{\"overtime_minutes\": 0, \"overtime_open_minutes\": 0}' AND e.detail->'overtime_open_minutes' <> '0' \
             AND e.detail->'requires_itemization' = 'false' AND NOT e.detail ?| array['attendance_holds', 'declared_holds'] \
           THEN NULL ELSE n.hours->'overtime_open_minutes' END), updated_at = now() \
         FROM jsonb_to_recordset($2) AS n(line_id uuid, hours jsonb) \
         WHERE e.run_id = $1 AND e.line_id = n.line_id AND e.kind = 'OVERTIME_ALLOWANCE' \
           AND (e.detail->'overtime_open_minutes', e.detail->'overtime_open_days') IS DISTINCT FROM (n.hours->'overtime_open_minutes', n.hours->'overtime_open_days')",
    )
    .bind(run_id)
    .bind(sqlx::types::Json(reviews))
    .execute(tx.as_mut())
    .await?;
    Ok(i64::try_from(raised.rows_affected()).unwrap_or(0))
}

/// Raises the exceptions of the run itself: someone a paid settlement keeps off it though their
/// exit was withdrawn, days no run lists, pay entered for other hours, a pension base of 0, and what
/// the group's previous run held. A hold of a line that left that run comes only with its person: on a run without them
/// nobody could act on it. One whose time was approved since is about nothing and stays behind.
pub(super) async fn raise_run_exceptions_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    period_end: Date,
) -> Result<i64, LifecycleError> {
    let reviews = crate::roster::review_withdrawn_exits_in_tx(tx, run_id).await?
        + crate::roster::ask_about_unlisted_days_in_tx(tx, run_id).await?
        + crate::roster::ask_about_kept_pay_in_tx(tx, run_id).await?
        + not_insured::ask_in_tx(tx, run_id, period_end).await?;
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
        WHERE e.status = 'HELD' AND e.detail->'overtime_open_minutes' IS DISTINCT FROM 'null'::jsonb AND (",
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

/// The imported pay of the lines that have no wage source, by import row. A row without any (a day's
/// attendance) is left out, as the amounts are read from a row's `payroll` alone.
pub(super) async fn imported_pay_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<HashMap<Uuid, Value>, sqlx::Error> {
    Ok(sqlx::query_as(
        "SELECT i.id, jsonb_build_object('payroll', i.canonical_row->'payroll') \
         FROM data_import_rows i \
         WHERE i.id IN ( \
             SELECT unnest(l.source_data_import_row_ids) FROM payroll_draft_lines l \
             WHERE l.run_id = $1 AND l.calculation_status <> 'VOID' \
               AND NOT EXISTS (SELECT 1 FROM payroll_wage_sources w \
                               WHERE w.org_id = l.org_id AND w.run_id = l.run_id AND w.employee_id = l.employee_id)) \
           AND jsonb_typeof(i.canonical_row->'payroll') = 'object'",
    )
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?
    .into_iter()
    .collect())
}

/// Opens the calculated lines to review, and blocks the others with their reasons.
pub(super) async fn write_line_results_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    calculated: &[LineCalculation],
    held_back: &[(Uuid, Value)],
) -> Result<(), sqlx::Error> {
    let (mut lines, mut reasons): (Vec<Uuid>, Vec<Value>) = held_back.iter().cloned().unzip();
    lines.extend(calculated.iter().map(|line| line.line_id));
    reasons.resize(lines.len(), json!([]));
    sqlx::query(
        "UPDATE payroll_draft_lines l SET blockers = n.blockers, updated_at = now(), \
           calculation_status = CASE WHEN n.blockers = '[]' THEN 'READY_FOR_REVIEW' ELSE 'BLOCKED_LEGAL_GATE' END \
         FROM unnest($1::uuid[], $2::jsonb[]) AS n(line_id, blockers) WHERE l.id = n.line_id",
    )
    .bind(&lines)
    .bind(&reasons)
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
