// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whom a run takes no pension from because their pay states a base of 0. A typed 0 may be a slip, so
//! the run names each of them once and somebody says why, unless a date on file does.
use console_kernel_core::KernelError;
use console_payroll_domain::national_pension_income_threshold_on;
use sqlx::{Postgres, Row, Transaction};
use time::Date;
use uuid::Uuid;

use super::LifecycleError;

/// Why somebody takes part in no pension.
const REASONS: [&str; 8] = [
    "OVER_60",
    "NEXT_MONTH",
    "LEAVE",
    "SHORT_HOURS",
    SHORT_STAY,
    "PUBLIC_PENSION",
    "FOREIGN",
    "OPTED_OUT",
];
const SHORT_STAY: &str = "UNDER_A_MONTH";

/// The date on file that says why line `l` of run `r` takes no pension on a base of 0: the month of the 60th birthday
/// is the last one insured, and somebody hired after the 1st is insured from the next month on.
macro_rules! said_by_a_date {
    () => {
        "(SELECT CASE WHEN (e.birth_date + interval '60 years')::date < date_trunc('month', r.period_end)::date THEN 'OVER_60' \
                      WHEN e.hire_on > date_trunc('month', r.period_end)::date THEN 'NEXT_MONTH' END \
          FROM person_employees_current e WHERE e.org_id = l.org_id AND e.id = l.employee_id)"
    };
}
pub(super) use said_by_a_date;

/// Asks about each line of the run calculated on a pension base of 0, unless a date on file says why or the answer of
/// an earlier run still holds. An answer ends with a base, stated since then or before in this run. What a month can
/// change ends with its month; a leave holds while one on file covers the whole month, and somebody's own wish until
/// they turn 18.
/// A base corrected to an amount takes the question back, and another 0 asks again.
/// Returns how many questions it adds or brings back.
pub(super) async fn ask_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let asked = sqlx::query(concat!(
        "WITH uninsured AS MATERIALIZED ( \
           SELECT l.* FROM payroll_draft_runs r \
           JOIN payroll_draft_lines l ON l.org_id = r.org_id AND l.run_id = r.id \
           JOIN ",
        calculation_in_force!("$1"),
        " LEFT JOIN person_employees_current e ON e.org_id = l.org_id AND e.id = l.employee_id \
           WHERE r.id = $1 AND c.pension_standard_monthly_income_won = 0 AND NOT EXISTS ( \
               SELECT 1 FROM payroll_run_exceptions q JOIN payroll_draft_runs a ON a.org_id = q.org_id AND a.id = q.run_id \
               WHERE q.org_id = l.org_id AND q.employee_id = l.employee_id AND q.status = 'CONFIRMED' \
                 AND q.detail->'pension_not_insured' = 'true' AND a.status <> 'VOID' AND a.period_end < r.period_start \
                 AND CASE q.resolved_reason \
                   WHEN 'OVER_60' THEN true WHEN 'PUBLIC_PENSION' THEN true WHEN 'FOREIGN' THEN true \
                   WHEN 'OPTED_OUT' THEN COALESCE((e.birth_date + interval '18 years')::date NOT BETWEEN a.period_end AND r.period_end, true) \
                   WHEN 'LEAVE' THEN COALESCE((SELECT v.event_type = 'LEAVE_OF_ABSENCE' \
                       AND entity_try_iso_date(v.effective_date) <= date_trunc('month', r.period_end)::date \
                       AND COALESCE(v.expected_return_date >= date_trunc('month', r.period_end)::date + interval '1 month', true) \
                     FROM employee_lifecycle_events v \
                     WHERE v.org_id = l.org_id AND v.employee_id = l.employee_id AND v.state IN ('APPLIED', 'SCHEDULED') \
                       AND v.event_type IN ('LEAVE_OF_ABSENCE', 'RETURN_FROM_LEAVE', 'TERMINATE') \
                       AND entity_try_iso_date(v.effective_date) < date_trunc('month', r.period_end)::date + interval '1 month' \
                       AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events x WHERE x.org_id = v.org_id \
                         AND x.voids_event_id = v.id AND x.state NOT IN ('CANCELLED', 'APPLY_FAILED')) \
                     ORDER BY entity_try_iso_date(v.effective_date) DESC, v.created_at DESC, v.id DESC LIMIT 1), false) \
                   ELSE false END \
                 AND NOT EXISTS ( \
                   SELECT 1 FROM payroll_draft_lines o JOIN payroll_draft_runs b ON b.org_id = o.org_id AND b.id = o.run_id \
                   JOIN payroll_line_calculations i ON i.org_id = o.org_id AND i.line_id = o.id \
                   WHERE o.org_id = q.org_id AND o.employee_id = q.employee_id \
                     AND i.pension_standard_monthly_income_won IS DISTINCT FROM 0 \
                     AND (b.id = r.id OR (b.status <> 'VOID' AND b.period_end > a.period_end AND b.period_end < r.period_start \
                       AND i.version = (SELECT max(v.version) FROM payroll_line_calculations v WHERE v.run_id = o.run_id))))) AND ",
        said_by_a_date!(),
        " IS NULL), insured AS ( \
           UPDATE payroll_run_exceptions x SET detail = x.detail || '{\"pension_not_insured\": false}', updated_at = now() \
           WHERE x.run_id = $1 AND x.detail->'pension_not_insured' = 'true' \
             AND NOT EXISTS (SELECT 1 FROM uninsured u WHERE u.id = x.line_id)) \
         INSERT INTO payroll_run_exceptions AS x \
           (org_id, run_id, line_id, employee_id, employee_display_name, kind, severity, summary_ko, detail) \
         SELECT u.org_id, u.run_id, u.id, u.employee_id, u.employee_display_name, 'ABSENCE_DEDUCTION', 'warn', \
                'pension_not_insured', '{\"pension_not_insured\": true}' FROM uninsured u \
         ON CONFLICT (org_id, run_id, line_id, kind) WHERE line_id IS NOT NULL \
         DO UPDATE SET detail = x.detail || excluded.detail, status = 'OPEN', resolved_at = NULL, resolved_by = NULL, \
           resolved_reason = NULL, updated_at = now() \
         WHERE x.detail->'pension_not_insured' = 'false'",
    ))
    .bind(run_id)
    .execute(tx.as_mut())
    .await?;
    Ok(asked.rows_affected())
}

/// Refuses an answer to such a question that is not one of the reasons, or that the record contradicts: short hours
/// with an income that is insured all the same, and less than a month two months running in one employment.
pub(super) async fn verify_answers(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    exceptions: &[Uuid],
    action: &str,
    reason: Option<&str>,
) -> Result<(), LifecycleError> {
    let asked = sqlx::query(concat!(
        "SELECT q.employee_display_name AS name, r.period_end, COALESCE(c.taxable_won, c.gross_won, 0) AS income_won, \
           EXISTS (SELECT 1 FROM payroll_run_exceptions p JOIN payroll_draft_runs a ON a.org_id = p.org_id AND a.id = p.run_id \
             WHERE p.org_id = q.org_id AND p.employee_id = q.employee_id AND p.status = 'CONFIRMED' AND p.resolved_reason = $3 \
               AND p.detail->'pension_not_insured' = 'true' AND a.status <> 'VOID' AND a.period_end < r.period_start \
               AND a.period_end >= GREATEST(r.period_start - 31, \
                 (SELECT e.hire_on FROM employees e WHERE e.org_id = q.org_id AND e.id = q.employee_id))) AS stayed \
         FROM payroll_run_exceptions q JOIN payroll_draft_runs r ON r.org_id = q.org_id AND r.id = q.run_id \
         LEFT JOIN payroll_draft_lines l ON l.org_id = q.org_id AND l.id = q.line_id LEFT JOIN ",
        calculation_in_force!("$1"),
        " WHERE q.run_id = $1 AND q.id = ANY($2) AND q.detail->'pension_not_insured' = 'true' \
         ORDER BY q.employee_display_name, q.id",
    ))
    .bind(run_id)
    .bind(exceptions)
    .bind(SHORT_STAY)
    .fetch_all(tx.as_mut())
    .await?;
    let Some(first) = asked.first() else {
        return Ok(());
    };
    let Some(reason) = reason.filter(|reason| action == "CONFIRM" && REASONS.contains(reason))
    else {
        return Err(LifecycleError::Refused(
            KernelError::validation("say why no pension is taken, or state the pension base")
                .with_code("pension_reason_needed"),
        ));
    };
    let insured_from_won = if reason == "SHORT_HOURS" {
        let month: Date = first.try_get("period_end")?;
        Some(national_pension_income_threshold_on(month)?.amount_won)
    } else {
        None
    };
    let mut names: Vec<String> = Vec::new();
    for row in &asked {
        let contradicted = match insured_from_won {
            Some(from) => row.try_get::<i64, _>("income_won")? >= from,
            None => reason == SHORT_STAY && row.try_get("stayed")?,
        };
        if contradicted {
            names.push(row.try_get("name")?);
        }
    }
    if names.is_empty() {
        return Ok(());
    }
    let refusal = if insured_from_won.is_some() {
        KernelError::validation("insured on this income, however short the hours")
            .with_code("pension_income_insured")
    } else {
        KernelError::validation("said to work less than a month the month before already")
            .with_code("pension_month_over")
    };
    Err(LifecycleError::NotUninsured {
        names,
        insured_from_won,
        refusal,
    })
}
