// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whom a run takes no pension from because their pay states a base of 0. A typed 0 may be a slip, so
//! the run names each of them once and somebody says why, unless a date on file does. And whom it asks whether they go on
//! with it after 60.
use console_kernel_core::KernelError;
use console_payroll_domain::national_pension_income_threshold_on;
use sqlx::postgres::PgRow;
use sqlx::{Postgres, Row, Transaction};
use time::Date;
use uuid::Uuid;

use super::{LifecycleError, run_head};
use crate::retro::{AFTER_60, FIRST_MONTH, Unowed};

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

/// What the dates on file say of the month line `l` of run `r` is for: the one its period ends in, whichever month it is
/// paid in and named after.
///
/// `unowed`: its pension, health and long-term care premiums are owed by the legal entity that employed the person on
/// the 1st: not by one they joined later in the month, nor after the month they left in. With no employer recorded for
/// that day the hire date decides, and without one the month is owed.
/// `short`: hired on the 1st and gone before the last day, they owe no pension; health insurance they do.
/// `over_sixty`: the month of the 60th birthday was the last one insured.
/// `wished`: what they said of a pension they do not owe, on this line or, after 60, in an earlier run since they were
/// hired. A base stated then is no such word.
/// `lapsed`: they went on, and the month of the 65th birthday, up to which one can apply for it, is over. That yes is
/// not carried on.
macro_rules! said_by_the_dates {
    () => {
        "(SELECT CASE WHEN e.exit_on < first.day THEN 'LEFT' \
                      WHEN employer.id <> g.legal_entity_id THEN 'OTHER_EMPLOYER' \
                      WHEN employer.id IS NULL AND e.hire_on > first.day THEN 'NEXT_MONTH' END AS unowed, \
                 COALESCE(e.hire_on = first.day AND e.exit_on < (first.day + interval '1 month')::date - 1, false) AS short, \
                 age.over_sixty, COALESCE(l.pension_wished, CASE WHEN NOT earlier.lapsed THEN earlier.wished END) AS wished, \
                 l.pension_wished IS NULL AND COALESCE(earlier.lapsed, false) AS lapsed \
          FROM (SELECT date_trunc('month', r.period_end)::date AS day) first \
          LEFT JOIN person_employees_current e ON e.org_id = l.org_id AND e.id = l.employee_id \
          CROSS JOIN LATERAL (SELECT COALESCE((e.birth_date + interval '60 years')::date < first.day, false) AS over_sixty, \
            (e.birth_date + interval '65 years')::date AS last) age \
          LEFT JOIN LATERAL (SELECT o.pension_wished AS wished, \
              o.pension_wished AND age.last < first.day AND age.last >= date_trunc('month', a.period_end)::date AS lapsed \
            FROM payroll_draft_lines o JOIN payroll_draft_runs a ON a.org_id = o.org_id AND a.id = o.run_id \
            WHERE age.over_sixty AND o.org_id = l.org_id AND o.employee_id = l.employee_id AND o.pension_wished IS NOT NULL \
              AND a.status <> 'VOID' AND a.period_end < r.period_start AND a.period_end >= COALESCE(e.hire_on, a.period_end) \
              AND date_trunc('month', a.period_end)::date > (e.birth_date + interval '60 years')::date \
            ORDER BY a.period_end DESC, o.updated_at DESC, o.id LIMIT 1) earlier ON true \
          LEFT JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id \
          LEFT JOIN LATERAL (SELECT a.legal_entity_id AS id FROM employment_assignments a \
            WHERE a.org_id = l.org_id AND a.employee_id = l.employee_id AND a.superseded_at IS NULL \
              AND a.legal_entity_id IS NOT NULL AND a.valid_from <= first.day AND (a.valid_to IS NULL OR a.valid_to > first.day) \
            ORDER BY a.valid_from DESC, a.id LIMIT 1) employer ON true)"
    };
}
pub(super) use said_by_the_dates;

/// Notes whether people pay a pension they do not owe: for the month they start in, unless on its 1st (National
/// Pension Act art. 17(1)), or after 60 (art. 13(1)). The next calculation follows it.
pub async fn wish_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    employees: &[Uuid],
    wished: bool,
) -> Result<(), LifecycleError> {
    // The run before its lines, as a calculation locks them.
    run_head(tx, run_id, true).await?;
    let noted: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE payroll_draft_lines SET pension_wished = $3, updated_at = now() \
         WHERE run_id = $1 AND employee_id = ANY($2) AND calculation_status <> 'VOID' RETURNING employee_id",
    )
    .bind(run_id)
    .bind(employees)
    .bind(wished)
    .fetch_all(tx.as_mut())
    .await?;
    if !employees.iter().all(|employee| noted.contains(employee)) {
        return Err(LifecycleError::NotFound);
    }
    Ok(())
}

/// What a line read with [`said_by_the_dates`] owes nothing for. A pension it does not owe is paid where the line or its
/// `register` says so. Over 60 nobody is asked for it unless the pay states a `base`, which only an insured person has, or
/// their yes has lapsed.
pub(super) fn unowed(
    row: &PgRow,
    base: Option<i64>,
    register: Option<bool>,
) -> Result<Unowed, sqlx::Error> {
    // Yes over no over nothing said.
    let wished = register.max(row.try_get("wished")?);
    let said: Option<String> = row.try_get("unowed")?;
    let health = ["LEFT", "OTHER_EMPLOYER", "NEXT_MONTH"]
        .into_iter()
        .find(|reason| said.as_deref() == Some(reason));
    let short: bool = row.try_get("short")?;
    let over_sixty: bool = row.try_get("over_sixty")?;
    let elsewhere = health.filter(|reason| *reason != "NEXT_MONTH");
    let unowed = health
        .or(short.then_some(SHORT_STAY))
        .or(over_sixty.then_some("OVER_60"));
    let pension = match unowed {
        Some(_) if elsewhere.is_none() && wished == Some(true) => None,
        Some(_) if over_sixty => elsewhere.or(Some("OVER_60")),
        unowed => unowed,
    };
    Ok(Unowed {
        pension,
        health,
        by_wish: (unowed.is_some() && pension.is_none()).then_some(if over_sixty {
            AFTER_60
        } else {
            FIRST_MONTH
        }),
        undecided: unowed == Some("OVER_60")
            && wished.is_none()
            && (row.try_get("lapsed")? || base.is_some_and(|won| won > 0)),
    })
}

/// Asks about each line of the run calculated on a pension base of 0, unless a date on file says why or the answer of
/// an earlier run still holds; and, with the amount, whether somebody over 60 goes on where [`unowed`] cannot tell, which
/// only [`wish_in_tx`] answers.
/// An answer ends with a base, stated since then or before in this run. What a month can change ends with its month. 60
/// or over is said only while no birth date is on file. A leave covers the month it starts in and the one it ends in,
/// unless it ends on the 1st (Enforcement Decree art. 61(6)). The wish of a minor ends when they turn 18. What may
/// change unseen is asked again in the first run of a year, with the answer of the year before.
/// A base corrected to an amount takes the question back, and another 0 asks again; so does an income that is insured
/// however short the hours, once it is stated after that answer.
/// And whether somebody without a birth date is under 60, while a pension is taken from them. The answer of an earlier run
/// of the year stands in this one with who gave it, so nobody is asked twice.
/// Returns how many questions it adds or brings back.
pub(super) async fn ask_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    period_end: Date,
) -> Result<u64, sqlx::Error> {
    // A month without an amount has no such answer either: `verify_answers` refuses it.
    let insured_from = national_pension_income_threshold_on(period_end).ok();
    let contradicted = sqlx::query(concat!(
        "UPDATE payroll_run_exceptions q SET status = 'OPEN', resolved_at = NULL, resolved_by = NULL, resolved_reason = NULL, \
           updated_at = now() \
         FROM payroll_draft_lines l JOIN ",
        calculation_in_force!("$1"),
        " WHERE q.run_id = $1 AND l.org_id = q.org_id AND l.id = q.line_id AND q.status = 'CONFIRMED' \
           AND q.detail->'pension_not_insured' = 'true' AND q.resolved_reason = 'SHORT_HOURS' \
           AND c.pension_standard_monthly_income_won = 0 AND COALESCE(c.taxable_won, c.gross_won) >= $2",
    ))
    .bind(run_id)
    .bind(insured_from.map(|threshold| threshold.amount_won))
    .execute(tx.as_mut())
    .await?;
    let asked: Vec<String> = sqlx::query_scalar(concat!(
        "WITH uninsured AS MATERIALIZED ( \
           SELECT l.*, birth.missing AS birth_date_missing, under_60.told_by, under_60.told_at, goes_on.won AS continues_won, COALESCE(goes_on.won IS NOT NULL AND day.sixty_five < day.first, false) AS over_65, CASE WHEN goes_on.won IS NULL THEN told.last_reason END AS last_reason \
           FROM payroll_draft_runs r \
           JOIN payroll_draft_lines l ON l.org_id = r.org_id AND l.run_id = r.id \
           JOIN ",
        calculation_in_force!("$1"),
        " LEFT JOIN person_employees_current e ON e.org_id = l.org_id AND e.id = l.employee_id \
           CROSS JOIN LATERAL (SELECT date_trunc('month', r.period_end)::date AS first, (e.birth_date + interval '18 years')::date AS adult, \
             (e.birth_date + interval '65 years')::date AS sixty_five) day \
           CROSS JOIN LATERAL (SELECT jsonb_path_query_first(c.deductions, '$[*] ? (@.code == \"NATIONAL_PENSION\")') AS taken) pension \
           CROSS JOIN LATERAL (SELECT pension.taken->'continues_won' AS won) goes_on \
           CROSS JOIN LATERAL (SELECT e.birth_date IS NULL AND e.id IS NOT NULL AND COALESCE((pension.taken->>'amount_won')::bigint, 0) > 0 AS missing) birth \
           LEFT JOIN LATERAL (SELECT q.resolved_by AS told_by, q.resolved_at AS told_at \
             FROM payroll_run_exceptions q JOIN payroll_draft_runs a ON a.org_id = q.org_id AND a.id = q.run_id \
             WHERE birth.missing AND q.org_id = l.org_id AND q.employee_id = l.employee_id AND q.status = 'CONFIRMED' \
               AND q.detail->'birth_date_missing' = 'true' AND a.status <> 'VOID' AND a.period_end < r.period_start \
               AND date_trunc('year', a.period_end) = date_trunc('year', r.period_end) \
             ORDER BY a.period_end DESC, q.resolved_at DESC, q.id LIMIT 1) under_60 ON true \
           CROSS JOIN LATERAL ( \
               SELECT (array_agg(CASE WHEN stands.yearly THEN q.resolved_reason END ORDER BY a.period_end DESC, q.resolved_at DESC))[1] AS last_reason, \
                 bool_or(CASE q.resolved_reason WHEN 'OVER_60' THEN e.birth_date IS NULL \
                   WHEN 'LEAVE' THEN COALESCE((SELECT CASE v.event_type \
                         WHEN 'LEAVE_OF_ABSENCE' THEN COALESCE(v.expected_return_date > day.first, true) \
                         WHEN 'RETURN_FROM_LEAVE' THEN entity_try_iso_date(v.effective_date) > day.first END \
                     FROM employee_lifecycle_events v \
                     WHERE v.org_id = l.org_id AND v.employee_id = l.employee_id AND v.state IN ('APPLIED', 'SCHEDULED') \
                       AND v.event_type IN ('LEAVE_OF_ABSENCE', 'RETURN_FROM_LEAVE', 'TERMINATE') \
                       AND entity_try_iso_date(v.effective_date) < day.first + interval '1 month' \
                       AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events x WHERE x.org_id = v.org_id \
                         AND x.voids_event_id = v.id AND x.state NOT IN ('CANCELLED', 'APPLY_FAILED')) \
                     ORDER BY entity_try_iso_date(v.effective_date) DESC, v.created_at DESC, v.id DESC LIMIT 1), false) \
                   ELSE stands.yearly AND (date_trunc('year', a.period_end) = date_trunc('year', r.period_end) \
                     OR COALESCE(q.resolved_reason = 'OPTED_OUT' AND day.adult > r.period_end, false)) END) AS holds \
               FROM payroll_run_exceptions q JOIN payroll_draft_runs a ON a.org_id = q.org_id AND a.id = q.run_id \
               CROSS JOIN LATERAL (SELECT CASE q.resolved_reason WHEN 'PUBLIC_PENSION' THEN true WHEN 'FOREIGN' THEN true \
                   WHEN 'OPTED_OUT' THEN COALESCE(day.adult NOT BETWEEN date_trunc('month', a.period_end) AND r.period_end, true) \
                   ELSE false END AS yearly) stands \
               WHERE q.org_id = l.org_id AND q.employee_id = l.employee_id AND q.status = 'CONFIRMED' \
                 AND q.detail->'pension_not_insured' = 'true' AND a.status <> 'VOID' AND a.period_end < r.period_start \
                 AND NOT EXISTS ( \
                   SELECT 1 FROM payroll_draft_lines o JOIN payroll_draft_runs b ON b.org_id = o.org_id AND b.id = o.run_id \
                   JOIN payroll_line_calculations i ON i.org_id = o.org_id AND i.line_id = o.id \
                   WHERE o.org_id = q.org_id AND o.employee_id = q.employee_id \
                     AND i.pension_standard_monthly_income_won IS DISTINCT FROM 0 \
                     AND (b.id = r.id OR (b.status <> 'VOID' AND b.period_end > a.period_end AND b.period_end < r.period_start \
                       AND i.version = (SELECT max(v.version) FROM payroll_line_calculations v WHERE v.run_id = o.run_id))))) told \
           WHERE r.id = $1 AND (goes_on.won IS NOT NULL OR birth.missing OR (c.pension_standard_monthly_income_won = 0 \
             AND told.holds IS NOT TRUE AND pension.taken->'none_because' IS NULL))), insured AS ( \
           UPDATE payroll_run_exceptions x SET detail = x.detail || '{\"pension_not_insured\": false}', updated_at = now() \
           WHERE x.run_id = $1 AND x.detail->'pension_not_insured' IS DISTINCT FROM 'false' \
             AND (x.detail->'pension_not_insured' = 'true' OR x.detail->'birth_date_missing' = 'true') \
             AND NOT EXISTS (SELECT 1 FROM uninsured u WHERE u.id = x.line_id)) \
         INSERT INTO payroll_run_exceptions AS x \
           (org_id, run_id, line_id, employee_id, employee_display_name, kind, severity, summary_ko, detail, status, resolved_by, resolved_at) \
         SELECT u.org_id, u.run_id, u.id, u.employee_id, u.employee_display_name, 'ABSENCE_DEDUCTION', 'warn', \
                asks.what, jsonb_build_object(asks.what, true) || CASE WHEN u.birth_date_missing THEN '{}' ELSE \
                  jsonb_build_object('last_reason', u.last_reason, 'continues_won', u.continues_won, 'over_65', u.over_65) END, \
                CASE WHEN u.told_by IS NULL THEN 'OPEN' ELSE 'CONFIRMED' END, u.told_by, u.told_at \
         FROM uninsured u CROSS JOIN LATERAL (SELECT CASE WHEN u.birth_date_missing THEN 'birth_date_missing' ELSE 'pension_not_insured' END AS what) asks \
         ON CONFLICT (org_id, run_id, line_id, kind) WHERE line_id IS NOT NULL \
         DO UPDATE SET summary_ko = excluded.summary_ko, detail = excluded.detail, status = excluded.status, resolved_at = excluded.resolved_at, \
           resolved_by = excluded.resolved_by, resolved_reason = NULL, updated_at = now() \
         WHERE x.detail->'pension_not_insured' = 'false' \
           OR x.detail->'birth_date_missing' IS DISTINCT FROM excluded.detail->'birth_date_missing' \
           OR x.detail->>'continues_won' IS DISTINCT FROM excluded.detail->>'continues_won' RETURNING x.status",
    ))
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?;
    let open = asked.iter().filter(|status| *status == "OPEN").count() as u64;
    Ok(contradicted.rows_affected() + open)
}

/// Refuses an answer to such a question that is not one of the reasons, or that the record contradicts: 60 or over
/// where the birth date on file says the month of the 60th birthday is not over; short hours with an income that is
/// insured all the same; and less than a month where the hire date, or without one the answer of the month before, says
/// more. An answer without a reason keeps the one of the year before.
pub(super) async fn verify_answers(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    exceptions: &[Uuid],
    action: &str,
    reason: Option<&str>,
) -> Result<(), LifecycleError> {
    verify_under_sixty(tx, run_id, exceptions, action).await?;
    let asked = sqlx::query(concat!(
        "SELECT q.employee_display_name AS name, r.period_end, COALESCE(c.taxable_won, c.gross_won, 0) AS income_won, \
           q.detail->>'last_reason' AS last_reason, q.detail->>'continues_won' IS NOT NULL AS over_sixty, \
           COALESCE((e.birth_date + interval '60 years')::date >= date_trunc('month', r.period_end)::date, false) AS under_sixty, \
           COALESCE(e.hire_on + interval '1 month' <= LEAST(r.period_end, e.exit_on) + 1, \
             EXISTS (SELECT 1 FROM payroll_run_exceptions p JOIN payroll_draft_runs a ON a.org_id = p.org_id AND a.id = p.run_id \
               WHERE p.org_id = q.org_id AND p.employee_id = q.employee_id AND p.status = 'CONFIRMED' AND p.resolved_reason = $3 \
                 AND p.detail->'pension_not_insured' = 'true' AND a.status <> 'VOID' AND a.period_end < r.period_start \
                 AND a.period_end >= r.period_start - 31)) AS stayed \
         FROM payroll_run_exceptions q JOIN payroll_draft_runs r ON r.org_id = q.org_id AND r.id = q.run_id \
         LEFT JOIN person_employees_current e ON e.org_id = q.org_id AND e.id = q.employee_id \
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
    for row in &asked {
        if row.try_get("over_sixty")? {
            return Err(LifecycleError::Refused(
                KernelError::validation("say whether they go on paying the pension after 60")
                    .with_code("pension_reason_needed"),
            ));
        }
    }
    if action == "CONFIRM" && reason.is_none() {
        let mut kept = true;
        for row in &asked {
            kept &= row.try_get::<Option<String>, _>("last_reason")?.is_some();
        }
        if kept {
            return Ok(());
        }
    }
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
            None if reason == "OVER_60" => row.try_get("under_sixty")?,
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
    } else if reason == "OVER_60" {
        KernelError::validation("insured until the month of the 60th birthday")
            .with_code("pension_under_60")
    } else {
        KernelError::validation("has worked for a month or longer").with_code("pension_month_over")
    };
    Err(LifecycleError::NotUninsured {
        names,
        insured_from_won,
        refusal,
    })
}

/// Somebody without a birth date is confirmed to be under 60 and in no other way, unless one on file says otherwise by now.
async fn verify_under_sixty(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    exceptions: &[Uuid],
    action: &str,
) -> Result<(), LifecycleError> {
    let asked: Vec<(String, bool)> = sqlx::query_as(
        "SELECT q.employee_display_name, \
           COALESCE((e.birth_date + interval '60 years')::date < date_trunc('month', r.period_end)::date, false) \
         FROM payroll_run_exceptions q JOIN payroll_draft_runs r ON r.org_id = q.org_id AND r.id = q.run_id \
         LEFT JOIN person_employees_current e ON e.org_id = q.org_id AND e.id = q.employee_id \
         WHERE q.run_id = $1 AND q.id = ANY($2) AND q.detail->'birth_date_missing' = 'true' \
         ORDER BY q.employee_display_name, q.id",
    )
    .bind(run_id)
    .bind(exceptions)
    .fetch_all(tx.as_mut())
    .await?;
    if !asked.is_empty() && action != "CONFIRM" {
        return Err(LifecycleError::Refused(
            KernelError::validation("say that they are under 60, or enter the birth date")
                .with_code("pension_reason_needed"),
        ));
    }
    let names: Vec<String> = asked
        .into_iter()
        .filter_map(|(name, over_sixty)| over_sixty.then_some(name))
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    Err(LifecycleError::NotUninsured {
        names,
        insured_from_won: None,
        refusal: KernelError::validation("60 or over by the birth date on file: calculate again")
            .with_code("pension_over_60"),
    })
}
