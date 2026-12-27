// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whom a run takes no pension from because their pay states a base of 0. A typed 0 may be a slip, so
//! the run names each of them once and somebody says why.
use console_kernel_core::KernelError;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::LifecycleError;

/// Why somebody takes part in no pension. `NEXT_MONTH` is said of one month only: the pension begins with the next.
const REASONS: [&str; 7] = [
    "OVER_60",
    "NEXT_MONTH",
    "LEAVE",
    "SHORT_HOURS",
    "PUBLIC_PENSION",
    "FOREIGN_SCHEME",
    "OPTED_OUT",
];

/// Asks about each line of the run calculated on a pension base of 0, unless the birth date on file says why (the
/// month of the 60th birthday is the last one insured) or an earlier run has the answer and no base came after it.
/// A base corrected to an amount takes the question back.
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
           WHERE r.id = $1 AND c.pension_standard_monthly_income_won = 0 \
             AND (e.birth_date IS NULL OR e.birth_date + interval '60 years' >= date_trunc('month', r.period_end)) \
             AND NOT EXISTS ( \
               SELECT 1 FROM payroll_run_exceptions q JOIN payroll_draft_runs a ON a.org_id = q.org_id AND a.id = q.run_id \
               WHERE q.org_id = l.org_id AND q.employee_id = l.employee_id AND q.status = 'CONFIRMED' \
                 AND q.detail->'pension_not_insured' = 'true' AND q.resolved_reason <> 'NEXT_MONTH' \
                 AND a.status <> 'VOID' AND a.period_end < r.period_start \
                 AND NOT EXISTS ( \
                   SELECT 1 FROM payroll_draft_lines o JOIN payroll_draft_runs b ON b.org_id = o.org_id AND b.id = o.run_id \
                   JOIN payroll_line_calculations i ON i.org_id = o.org_id AND i.line_id = o.id \
                     AND i.version = (SELECT max(v.version) FROM payroll_line_calculations v WHERE v.run_id = o.run_id) \
                   WHERE o.org_id = q.org_id AND o.employee_id = q.employee_id AND b.status <> 'VOID' \
                     AND b.period_end > a.period_end AND b.period_end < r.period_start \
                     AND i.pension_standard_monthly_income_won IS DISTINCT FROM 0)) \
         ), insured AS ( \
           UPDATE payroll_run_exceptions x SET detail = x.detail || '{\"pension_not_insured\": false}', updated_at = now() \
           WHERE x.run_id = $1 AND x.detail->'pension_not_insured' = 'true' \
             AND NOT EXISTS (SELECT 1 FROM uninsured u WHERE u.id = x.line_id)) \
         INSERT INTO payroll_run_exceptions AS x \
           (org_id, run_id, line_id, employee_id, employee_display_name, kind, severity, summary_ko, detail) \
         SELECT u.org_id, u.run_id, u.id, u.employee_id, u.employee_display_name, 'ABSENCE_DEDUCTION', 'warn', \
                'pension_not_insured', '{\"pension_not_insured\": true}' FROM uninsured u \
         ON CONFLICT (org_id, run_id, line_id, kind) WHERE line_id IS NOT NULL \
         DO UPDATE SET detail = x.detail || excluded.detail, updated_at = now() \
         WHERE x.detail->'pension_not_insured' = 'false'",
    ))
    .bind(run_id)
    .execute(tx.as_mut())
    .await?;
    Ok(asked.rows_affected())
}

/// Refuses an answer to such a question that is not one of the reasons.
pub(super) async fn verify_answers(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    exceptions: &[Uuid],
    action: &str,
    reason: Option<&str>,
) -> Result<(), LifecycleError> {
    if action == "CONFIRM" && reason.is_some_and(|reason| REASONS.contains(&reason)) {
        return Ok(());
    }
    let asked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_run_exceptions \
         WHERE run_id = $1 AND id = ANY($2) AND detail->'pension_not_insured' = 'true')",
    )
    .bind(run_id)
    .bind(exceptions)
    .fetch_one(tx.as_mut())
    .await?;
    if !asked {
        return Ok(());
    }
    Err(LifecycleError::Refused(
        KernelError::validation("say why no pension is taken, or state the pension base")
            .with_code("pension_reason_needed"),
    ))
}
