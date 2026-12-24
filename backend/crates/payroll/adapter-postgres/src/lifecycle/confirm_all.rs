// SPDX-License-Identifier: LicenseRef-Proprietary
//! One answer to the open questions of a kind that need no figure any more.
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{LifecycleError, invalid_state, of_a_line_on_the_run, run_head};

/// The people, days and won that confirming a kind's questions settles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
pub struct ConfirmAll {
    pub kind: String,
    pub people: i64,
    pub days: i64,
    pub won: i64,
}

/// `$then`, after `settled`: run `$1`'s open questions, each with the retroactive pay entered on the
/// run for the months it asks about. `won` is null where pay may be due and none is entered: for
/// time past the schedule, and for whoever is not known to be paid by the month. It is null too for
/// pay entered for days that are recorded since.
macro_rules! settled {
    ($then:literal) => {
        concat!(
            "WITH settled AS (SELECT x.id, x.kind, x.employee_id, asked.days, \
                 CASE WHEN asked.days = 0 THEN CASE WHEN paid.won = 0 THEN 0 END \
                   WHEN paid.won <> 0 OR NOT asked.owed THEN paid.won END AS won \
               FROM (SELECT id, org_id, run_id, kind, employee_id, detail->'late_clock_days' AS late FROM payroll_run_exceptions \
                 WHERE run_id = $1 AND status = 'OPEN' AND detail ? 'late_clock_days' AND ",
            of_a_line_on_the_run!(),
            ") x CROSS JOIN LATERAL (SELECT count(*) AS days, min(d->>'work_date') AS first, max(d->>'work_date') AS last, \
                   COALESCE(bool_or((d->>'owed')::boolean OR COALESCE( \
                     (SELECT c.pay_unit FROM employee_contracts c WHERE c.org_id = x.org_id AND c.employee_id = x.employee_id \
                       AND (d->>'work_date')::date BETWEEN c.start_date AND COALESCE(c.end_date, 'infinity') \
                       AND NOT EXISTS (SELECT 1 FROM employee_contracts s WHERE s.org_id = c.org_id AND s.supersedes_id = c.id) \
                       ORDER BY c.start_date DESC, c.created_at DESC LIMIT 1), \
                     (SELECT p.pay_unit FROM employee_employment_profiles p WHERE p.org_id = x.org_id AND p.employee_id = x.employee_id), \
                     'HOURLY') NOT IN ('MONTHLY', 'ANNUAL')), false) AS owed \
                 FROM jsonb_array_elements(x.late) d) asked \
               CROSS JOIN LATERAL (SELECT COALESCE(sum(a.delta_base_won + a.delta_overtime_won + a.delta_other_taxable_won \
                     + a.delta_nontaxable_won), 0)::bigint AS won \
                 FROM payroll_retro_adjustments a WHERE a.org_id = x.org_id AND a.run_id = x.run_id AND a.employee_id = x.employee_id \
                   AND a.adjustment_kind = 'RETRO' AND (asked.days = 0 OR a.source_period <= left(asked.last, 7) \
                     AND COALESCE(a.source_period_end, a.source_period) >= left(asked.first, 7))) paid) ",
            $then
        )
    };
}

pub async fn confirm_all_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
) -> Result<Vec<ConfirmAll>, LifecycleError> {
    Ok(sqlx::query_as(settled!(
        "SELECT kind, count(DISTINCT employee_id) AS people, sum(days)::bigint AS days, sum(won)::bigint AS won \
         FROM settled WHERE won IS NOT NULL GROUP BY kind ORDER BY kind"
    ))
    .bind(run)
    .fetch_all(tx.as_mut())
    .await?)
}

/// Confirms what `shown` counted, or nothing where that changed since, and returns the questions.
pub async fn resolve_all_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    actor: Uuid,
    shown: &ConfirmAll,
) -> Result<Vec<Uuid>, LifecycleError> {
    let run = run_head(tx, run_id, true).await?;
    let run = run.ok_or(LifecycleError::NotFound)?;
    if run.status != "CALCULATED" {
        return Err(invalid_state("resolve exceptions for", &run.status));
    }
    if !confirm_all_in_tx(tx, run_id).await?.contains(shown) {
        return Err(LifecycleError::StaleVersion);
    }
    Ok(sqlx::query_scalar(settled!(
        "UPDATE payroll_run_exceptions e SET status = 'CONFIRMED', resolved_by = $3, resolved_at = now(), updated_at = now() \
         FROM settled WHERE settled.id = e.id AND settled.won IS NOT NULL AND e.kind = $2 RETURNING e.id"
    ))
    .bind(run_id)
    .bind(&shown.kind)
    .bind(actor)
    .fetch_all(tx.as_mut())
    .await?)
}
