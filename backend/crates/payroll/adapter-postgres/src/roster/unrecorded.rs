// SPDX-License-Identifier: LicenseRef-Proprietary
//! Planned work days that a closed month holds without a record, at zero minutes. A first close
//! refuses one that has passed, so either the month was closed before the day came or it was
//! reopened and locked again without one: nobody has said yet whether the person worked.
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// Whether snapshot day `d` is one: no leave, no day off and no recorded absence.
macro_rules! unrecorded {
    () => {
        "d.scheduled_minutes > 0 AND d.entry_kind IS NULL AND d.off_work IS NULL"
    };
}

/// The day run `$run` was last calculated on, or today. Its own days from then on were still to
/// come: it states them, and the next run asks. So a run waiting for approval stays approvable.
macro_rules! calculated_on {
    ($run:literal) => {
        concat!(
            "COALESCE((SELECT (max(k.created_at) AT TIME ZONE 'Asia/Seoul')::date FROM payroll_line_calculations k \
               WHERE k.org_id = ", $run, ".org_id AND k.run_id = ", $run, ".id), entity_today())"
        )
    };
}

/// Whether the base pay of `d`'s person is fixed for the month, by the contract in force on the
/// day, else by their employment profile. Where neither says, it may depend on the day.
macro_rules! paid_by_the_month {
    () => {
        "COALESCE((SELECT k.pay_unit FROM employee_contracts k WHERE k.org_id = d.org_id AND k.employee_id = d.employee_id \
             AND d.work_date BETWEEN k.start_date AND COALESCE(k.end_date, 'infinity') \
             AND NOT EXISTS (SELECT 1 FROM employee_contracts n WHERE n.org_id = k.org_id AND n.supersedes_id = k.id) \
             ORDER BY k.start_date DESC, k.created_at DESC LIMIT 1), \
           (SELECT f.pay_unit FROM employee_employment_profiles f WHERE f.org_id = d.org_id AND f.employee_id = d.employee_id), \
           '') IN ('MONTHLY', 'ANNUAL')"
    };
}

/// People, and the days they share.
#[derive(Debug, Clone, Copy, sqlx::FromRow)]
pub(crate) struct Unrecorded {
    pub monthly: bool,
    pub to_come: bool,
    pub people: i64,
    pub days: i64,
}

/// The attendance period's unrecorded days of `people` on a pay group's regular run, by whether
/// their base pay is fixed for the month and whether the day was still to come. `retired` are
/// the snapshots a close would replace.
pub(crate) async fn unrecorded_days_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    people: &[Option<Uuid>],
    retired: &[Uuid],
) -> Result<Vec<Unrecorded>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT monthly, NOT monthly AND to_come AS to_come, count(DISTINCT employee_id) AS people, count(DISTINCT work_date) AS days \
         FROM (SELECT d.employee_id, d.work_date, d.to_come, ", paid_by_the_month!(), " AS monthly \
           FROM (SELECT DISTINCT ON (s.employee_id, s.work_date) s.*, s.work_date >= ", calculated_on!("r"), " AS to_come \
             FROM payroll_draft_runs r \
             JOIN attendance_close_snapshots t ON t.org_id = r.org_id AND t.superseded_at IS NULL AND t.id <> ALL($3) \
             JOIN attendance_close_snapshot_days s ON s.org_id = t.org_id AND s.snapshot_id = t.id AND s.employee_id = ANY($2) \
              AND s.work_date BETWEEN COALESCE(r.variable_period_start, r.period_start) AND COALESCE(r.variable_period_end, r.period_end) \
             WHERE r.id = $1 AND r.kind = 'REGULAR' AND r.pay_group_id IS NOT NULL \
             ORDER BY s.employee_id, s.work_date, t.taken_at DESC) d \
           WHERE ", unrecorded!(), ") found \
         GROUP BY 1, 2 ORDER BY 1, 2",
    ))
    .bind(run)
    .bind(people)
    .bind(retired)
    .fetch_all(tx.as_mut())
    .await
}
