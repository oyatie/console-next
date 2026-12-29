// SPDX-License-Identifier: LicenseRef-Proprietary
//! Days that a closed month holds without a record, at zero minutes: work days planned, and days without a
//! schedule. Once the company has started, a first close refuses one that has passed. So the day was still to come at
//! the close, the month was reopened and locked again without it, or it was before the company started: nobody has
//! said yet whether the person worked. So it is for the days from a hire to a first placement, which
//! no close holds.
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

/// The minutes snapshot day `d` was planned as, a shift on a public holiday included.
macro_rules! planned_minutes {
    () => {
        "COALESCE(d.planned_minutes, d.scheduled_minutes)"
    };
}

/// Whether snapshot day `d` is one: no leave, no day off and no recorded absence.
macro_rules! unrecorded {
    () => {
        concat!(
            "(",
            planned_minutes!(),
            " > 0 OR d.day_kind = 'NO_SCHEDULE') AND d.entry_kind IS NULL AND d.off_work IS NULL"
        )
    };
}

/// The days from `$from` to `$to` that employee `e` was hired for but not placed yet, as `work_date`,
/// with the first placement as `placed_from`. A day the snapshots `$kept` hold is paid from them.
macro_rules! unplaced_days {
    ($from:literal, $to:literal, $kept:literal) => {
        concat!(
            "SELECT work_date, own.placed AS placed_from FROM (SELECT GREATEST(", $from, ", e.hire_on) AS first, ",
            held_from!($from), " AS placed OFFSET 0) own \
             CROSS JOIN LATERAL (SELECT own.first + n AS work_date FROM generate_series(0, LEAST(own.placed, ", $to, " + 1) - own.first - 1) n) d \
             WHERE NOT EXISTS (SELECT 1 FROM attendance_close_snapshot_days h WHERE h.org_id = e.org_id \
               AND h.employee_id = e.id AND h.work_date = d.work_date AND h.snapshot_id = ANY(", $kept, "))"
        )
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

/// What `d`'s person is paid by on the day: payroll's own wage record in force, else the
/// contract, else the employment profile. None where nothing says, which stops nothing.
macro_rules! paid_by {
    () => {
        "COALESCE((SELECT w.wage_kind FROM employee_contract_wages w WHERE w.org_id = d.org_id AND w.employee_id = d.employee_id \
             AND w.effective_from <= d.work_date ORDER BY w.effective_from DESC LIMIT 1), \
           (SELECT k.pay_unit FROM employee_contracts k WHERE k.org_id = d.org_id AND k.employee_id = d.employee_id \
             AND d.work_date BETWEEN k.start_date AND COALESCE(k.end_date, 'infinity') \
             AND NOT EXISTS (SELECT 1 FROM employee_contracts n WHERE n.org_id = k.org_id AND n.supersedes_id = k.id) \
             ORDER BY k.start_date DESC, k.created_at DESC LIMIT 1), \
           (SELECT f.pay_unit FROM employee_employment_profiles f WHERE f.org_id = d.org_id AND f.employee_id = d.employee_id))"
    };
}

/// The runs whose days run `c` asks about: itself and its group's approved ones before it.
macro_rules! asked_runs {
    () => {
        "r.org_id = c.org_id AND r.pay_group_id = c.pay_group_id AND r.kind = c.kind \
         AND (r.id = c.id OR r.period_end < c.period_start \
              AND r.status IN ('APPROVED', 'DISBURSEMENT_SCHEDULED', 'PAID', 'ISSUED'))"
    };
}

/// The days that need no new question on run `$1`: those another run names, and those of its own
/// questions that somebody has answered, with the question as `id`.
macro_rules! answered_days {
    () => {
        r#"SELECT q.id, q.run_id, q.employee_id, g.legal_entity_id, days."from", days."to"
        FROM payroll_draft_runs c
        JOIN payroll_run_exceptions q ON q.org_id = c.org_id AND q.carried_from_run_id IS NULL AND (q.run_id <> c.id OR q.status <> 'OPEN')
        JOIN payroll_draft_runs r ON r.org_id = q.org_id AND r.id = q.run_id AND r.status <> 'VOID'
        JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id
        CROSS JOIN LATERAL jsonb_to_recordset(COALESCE(q.detail->'uncounted_days', '[]')
            || CASE WHEN q.run_id = c.id THEN '[]' ELSE COALESCE(q.detail->'unlisted_days', '[]') END) days("from" date, "to" date)
        WHERE c.id = $1"#
    };
}

/// The CTE `uncounted`: the unrecorded days of run `$1`'s lines and of its group's last approved
/// ones, as spans of a person with the minutes planned, and the days before a first placement where
/// no imported attendance pays them, with the day it started. Each day is asked about by the run it had
/// passed for when that run was calculated, else by the next, for which `counted_in` is the month
/// that counted it as zero. Only pay by the hour or day depends on them. `answer` is the answered
/// question that already has them: it keeps its days for as long as they have no record.
macro_rules! uncounted_days {
    () => { concat!(
    "answered AS MATERIALIZED (", answered_days!(), "
    ), latest AS MATERIALIZED (
        SELECT DISTINCT ON (r.id = c.id) r.id, r.org_id, g.legal_entity_id, r.period_start, r.period_end, r.attribution_month,
               COALESCE(r.variable_period_start, r.period_start) AS first, COALESCE(r.variable_period_end, r.period_end) AS last, ",
    calculated_on!("c"),
    " AS calculated_on
        FROM payroll_draft_runs c JOIN payroll_draft_runs r ON ",
    asked_runs!(),
    " JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id
        WHERE c.id = $1 AND c.kind = 'REGULAR' ORDER BY r.id = c.id, r.period_end DESC
    ), uncounted AS (
        SELECT org_id, employee_id, counted_in, answer, placed_from, sum(minutes) AS minutes, daterange(min(day), max(day), '[]') AS days
        FROM (SELECT org_id, employee_id, counted_in, answer, placed_from, minutes, day,
                     day - row_number() OVER (PARTITION BY org_id, employee_id, counted_in, answer, placed_from ORDER BY day)::int AS run
              FROM (
            SELECT DISTINCT ON (l.org_id, l.employee_id, d.work_date) l.org_id, l.employee_id, d.work_date AS day, d.minutes, d.placed_from,
                   CASE WHEN r.id <> $1 THEN to_char(r.attribution_month, 'YYYY-MM') END AS counted_in, told.id AS answer
            FROM latest r
            JOIN payroll_draft_lines l ON l.org_id = r.org_id AND l.run_id = r.id AND l.calculation_status <> 'VOID'
            CROSS JOIN LATERAL (
                SELECT e.org_id, e.id, e.hire_on, e.exit_on FROM employees e
                WHERE e.org_id = r.org_id AND e.id = l.employee_id AND e.merged_into_employee_id IS NULL OFFSET 0) e
            CROSS JOIN LATERAL (
                SELECT d.org_id, d.employee_id, d.work_date, d.snapshot_id, ",
    planned_minutes!(),
    " AS minutes, NULL::date AS placed_from FROM attendance_close_snapshot_days d
                WHERE d.org_id = l.org_id AND d.snapshot_id = ANY(l.attendance_snapshot_ids) AND d.employee_id = l.employee_id
                  AND d.work_date BETWEEN GREATEST(r.first, e.hire_on) AND LEAST(r.last, e.exit_on, r.calculated_on - 1) AND ",
    unrecorded!(),
    " UNION ALL SELECT l.org_id, l.employee_id, u.work_date, NULL, 0, u.placed_from FROM (",
    unplaced_days!("r.first", "LEAST(r.last, e.exit_on, r.calculated_on - 1)", "l.attendance_snapshot_ids"),
    ") u WHERE l.time_source = 'CLOSED_ATTENDANCE' OR l.attendance_source_row_count + l.attendance_event_count = 0",
    // Without the fences the planner may start from everybody's days, or go over them again for each employee.
    r#" OFFSET 0) d
            LEFT JOIN answered told ON told.employee_id = l.employee_id AND told.legal_entity_id = r.legal_entity_id
             AND d.work_date BETWEEN told."from" AND told."to"
            WHERE (told.id IS NULL OR told.run_id = $1) AND NOT EXISTS (
                SELECT 1 FROM attendance_close_snapshot_days n
                JOIN attendance_close_snapshots o ON o.org_id = n.org_id AND o.id = n.snapshot_id
                JOIN attendance_close_snapshots t ON t.org_id = d.org_id AND t.id = d.snapshot_id
                WHERE n.org_id = d.org_id AND n.snapshot_id = ANY(l.attendance_snapshot_ids) AND n.employee_id = d.employee_id
                  AND n.work_date = d.work_date AND o.taken_at > t.taken_at)
              AND "#,
    paid_by!(),
    " NOT IN ('MONTHLY', 'ANNUAL') AND NOT ",
    final_pay_settled!(
        "r.org_id",
        "l.employee_id",
        "r.legal_entity_id",
        "r.period_start",
        "r.period_end"
    ),
    "
            ORDER BY l.org_id, l.employee_id, d.work_date, r.id = $1 DESC) one) u
        GROUP BY org_id, employee_id, counted_in, answer, placed_from, run
    )"
    ) };
}

/// A changed line of someone on the roster who is not employed or not placed yet on any day of the attendance
/// period, which the new close so holds for no day: their attendance time is none, read from
/// the same closes, now current, so the line stays tracked. `$1` is the run.
pub(in crate::roster) const NO_ATTENDANCE_DAYS_SQL: &str = concat!(
    "UPDATE payroll_draft_lines x SET work_days = 0, work_days_exact = 0, regular_hours = 0, \
       regular_minutes = 0, overtime_hours = 0, overtime_minutes = 0, night_hours = 0, night_minutes = 0, \
       holiday_hours = 0, holiday_minutes = 0, holiday_overtime_minutes = 0, updated_at = now(), blockers = '[]'::jsonb, \
       attendance_snapshot_ids = ARRAY(SELECT DISTINCT n.id FROM unnest(x.attendance_snapshot_ids) sid \
         JOIN attendance_close_snapshots s ON s.org_id = x.org_id AND s.id = sid \
         JOIN attendance_close_snapshots n ON n.org_id = s.org_id AND n.close_id = s.close_id \
         WHERE NOT ",
    snapshot_changed!("n"),
    " ORDER BY n.id) \
     FROM payroll_draft_runs r, employees e \
     WHERE r.org_id = x.org_id AND r.id = x.run_id AND e.org_id = x.org_id AND e.id = x.employee_id \
       AND x.id IN (",
    changed_lines!(),
    ") AND ",
    held_from!(
        "COALESCE(r.variable_period_start, r.period_start)",
        "x.attendance_source_row_count + x.attendance_event_count = 0"
    ),
    " > LEAST(COALESCE(r.variable_period_end, r.period_end), e.exit_on)"
);

/// What a run does about unrecorded days, the people they are of and the days they share.
#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct Unrecorded {
    pub code: String,
    pub people: i64,
    pub days: i64,
    pub first: Date,
    pub last: Date,
    /// Up to 50 of the people whose wage unit nothing says.
    pub unsaid: Vec<Uuid>,
}

/// The attendance period's unrecorded days of `people` on a pay group's regular run, by what the
/// run does about them: the wage unit decides, then whether the day was still to come. `retired`
/// are the snapshots a close would replace, `bare` the people without imported attendance, whose days
/// before a first placement count too. The days are read person by person: joined to the closes
/// as one set, everyone's were read again for each close there has ever been.
pub(crate) async fn unrecorded_days_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    people: &[Option<Uuid>],
    bare: &[Option<Uuid>],
    retired: &[Uuid],
) -> Result<Vec<Unrecorded>, sqlx::Error> {
    sqlx::query_as(concat!(
        "WITH r AS MATERIALIZED (SELECT r.org_id, COALESCE(r.variable_period_start, r.period_start) AS first, \
             COALESCE(r.variable_period_end, r.period_end) AS last, ", calculated_on!("r"), " AS calculated_on, \
             ARRAY(SELECT s.id FROM attendance_close_snapshots s \
                   WHERE s.org_id = r.org_id AND s.superseded_at IS NULL AND s.id <> ALL($3) \
                     AND s.month BETWEEN COALESCE(r.variable_period_start, r.period_start) - 30 \
                                     AND COALESCE(r.variable_period_end, r.period_end) ORDER BY s.taken_at DESC) AS kept \
           FROM payroll_draft_runs r WHERE r.id = $1 AND r.kind = 'REGULAR' AND r.pay_group_id IS NOT NULL), \
         found AS (SELECT d.employee_id, d.work_date, CASE \
             WHEN unit IS NULL THEN 'wage_unit_missing' WHEN unit IN ('MONTHLY', 'ANNUAL') THEN 'days_in_monthly_pay' \
             WHEN d.work_date >= r.calculated_on THEN 'days_to_come' ELSE 'days_asked' END AS code \
           FROM r CROSS JOIN unnest($2) AS who(id) \
           CROSS JOIN LATERAL (SELECT d.org_id, d.employee_id, d.work_date FROM ( \
             SELECT DISTINCT ON (s.work_date) s.* FROM attendance_close_snapshot_days s \
             WHERE s.org_id = r.org_id AND s.employee_id = who.id \
               AND s.work_date BETWEEN r.first AND r.last AND s.snapshot_id = ANY(r.kept) \
             ORDER BY s.work_date, array_position(r.kept, s.snapshot_id)) d WHERE ", unrecorded!(), " \
             UNION ALL SELECT e.org_id, e.id, u.work_date FROM employees e \
             CROSS JOIN LATERAL (", unplaced_days!("r.first", "LEAST(r.last, e.exit_on)", "r.kept"), ") u \
             WHERE e.org_id = r.org_id AND e.id = who.id AND e.id = ANY($4)) d \
           CROSS JOIN LATERAL (SELECT ", paid_by!(), " AS unit OFFSET 0) paid) \
         SELECT code, count(DISTINCT employee_id) AS people, count(DISTINCT work_date) AS days, \
                min(work_date) AS first, max(work_date) AS last, \
                CASE WHEN code = 'wage_unit_missing' THEN (array_agg(DISTINCT employee_id))[:50] ELSE '{}' END AS unsaid \
         FROM found GROUP BY code \
         ORDER BY array_position(ARRAY['days_asked', 'days_to_come', 'days_in_monthly_pay'], code)",
    ))
    .bind(run)
    .bind(people)
    .bind(retired)
    .bind(bare)
    .fetch_all(tx.as_mut())
    .await
}
