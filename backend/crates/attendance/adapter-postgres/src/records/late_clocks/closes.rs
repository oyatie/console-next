// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the closes and payroll locks of a range of days left out or took in. A range may span years
//! of closed months, so the clock events are found by day and by when they were stored.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use console_platform_db::payroll_locks_by_day;
use sqlx::{Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

/// Everyone's clocked days of `$2..=$3` that a close may have left out: with a clock event stored
/// after the first close or lock of the day, a night's clock-out on the date after included, or
/// closed before the day had ended and not recorded in a current close.
const LEFT_SQL: &str = "WITH closed AS ( \
     SELECT period_start AS first, period_end AS last, locked_at AS at FROM period_locks \
      WHERE org_id = $1 AND domain = 'payroll' AND period_start <= $3 AND period_end >= $2 \
     UNION ALL \
     SELECT month, (month + interval '1 month')::date - 1, closed_at FROM attendance_month_closes \
      WHERE org_id = $1 AND month BETWEEN date_trunc('month', $2::date)::date AND $3 \
   ), days AS MATERIALIZED ( \
     SELECT c.first + n AS day, min(c.at) AS at \
     FROM (SELECT GREATEST(first, $2) AS first, LEAST(last, $3) AS last, at FROM closed) c \
     CROSS JOIN LATERAL generate_series(0, c.last - c.first) n GROUP BY 1 \
   ) \
   SELECT found.employee_id, d.day FROM days d CROSS JOIN LATERAL ( \
     SELECT e.employee_id FROM employee_attendance_records e \
      WHERE e.org_id = $1 AND e.work_date = d.day AND e.created_at > d.at \
     UNION \
     SELECT e.employee_id FROM employee_attendance_records e \
      WHERE e.org_id = $1 AND e.work_date = d.day + 1 AND e.created_at > d.at AND e.kind <> 'CLOCK_IN' \
        AND NOT EXISTS (SELECT 1 FROM employee_attendance_records i \
          WHERE i.org_id = $1 AND i.work_date = e.work_date AND i.employee_id = e.employee_id \
            AND i.kind = 'CLOCK_IN' AND i.occurred_at < e.occurred_at) \
     UNION \
     SELECT e.employee_id FROM employee_attendance_records e \
      WHERE e.org_id = $1 AND e.work_date = d.day AND d.at < (d.day + 1)::timestamp AT TIME ZONE 'Asia/Seoul' \
        AND NOT EXISTS (SELECT 1 FROM attendance_close_snapshot_days s \
          JOIN attendance_close_snapshots t ON t.org_id = s.org_id AND t.id = s.snapshot_id \
          WHERE s.org_id = $1 AND s.employee_id = e.employee_id AND s.work_date = d.day \
            AND s.entry_kind IS NOT NULL AND t.superseded_at IS NULL) \
   ) found ORDER BY d.day";

/// The days that a workplace's close covered before the time given with each. A company-wide close
/// has a payroll lock instead.
const WORKPLACE_CLOSED_SQL: &str = "SELECT DISTINCT d.employee_id, d.day \
   FROM unnest($2::uuid[], $3::date[], $4::timestamptz[]) d(employee_id, day, before) \
   JOIN attendance_month_closes c ON c.org_id = $1 AND c.month = date_trunc('month', d.day)::date AND c.closed_at < d.before \
   JOIN employment_assignments a ON a.org_id = $1 AND a.employee_id = d.employee_id AND a.superseded_at IS NULL \
     AND a.valid_from <= d.day AND (a.valid_to IS NULL OR a.valid_to > d.day) \
   JOIN workplaces w ON w.org_id = $1 AND w.id = a.workplace_id AND w.default_branch_id = c.branch_id";

/// Which of the days a current close holds with what was recorded by the time given with each.
const TAKEN_IN_SQL: &str = "SELECT d.employee_id, d.day \
   FROM unnest($2::uuid[], $3::date[], $4::timestamptz[]) d(employee_id, day, recorded_at) \
   WHERE EXISTS (SELECT 1 FROM attendance_close_snapshot_days s \
     JOIN attendance_close_snapshots t ON t.org_id = s.org_id AND t.id = s.snapshot_id \
     WHERE s.org_id = $1 AND s.employee_id = d.employee_id AND s.work_date = d.day \
       AND t.superseded_at IS NULL AND t.taken_at > d.recorded_at)";

/// A person's day with a time that its close is compared with.
pub(super) type DayAt = (Uuid, Date, OffsetDateTime);

/// The days of one calendar month that a close may have left out, and whose.
pub(super) struct LeftDays {
    pub(super) first: Date,
    pub(super) last: Date,
    pub(super) people: BTreeSet<Uuid>,
}

/// [`LEFT_SQL`] by month, oldest first: the days of one are close together.
pub(super) async fn left_by_month(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    (first, last): (Date, Date),
) -> Result<Vec<LeftDays>, sqlx::Error> {
    let days: Vec<(Uuid, Date)> = sqlx::query_as(LEFT_SQL)
        .bind(org)
        .bind(first)
        .bind(last)
        .fetch_all(tx.as_mut())
        .await?;
    let mut months = BTreeMap::<_, LeftDays>::new();
    for (person, day) in days {
        let month = months.entry((day.year(), u8::from(day.month())));
        let month = month.or_insert_with(|| LeftDays {
            first: day,
            last: day,
            people: BTreeSet::new(),
        });
        month.last = day;
        month.people.insert(person);
    }
    Ok(months.into_values().collect())
}

/// Those of the days that `sql` finds.
async fn found(
    tx: &mut Transaction<'_, Postgres>,
    sql: &'static str,
    org: Uuid,
    days: &[DayAt],
) -> Result<HashSet<(Uuid, Date)>, sqlx::Error> {
    let found: Vec<(Uuid, Date)> = sqlx::query_as(sql)
        .bind(org)
        .bind(days.iter().map(|d| d.0).collect::<Vec<_>>())
        .bind(days.iter().map(|d| d.1).collect::<Vec<_>>())
        .bind(days.iter().map(|d| d.2).collect::<Vec<_>>())
        .fetch_all(tx.as_mut())
        .await?;
    Ok(found.into_iter().collect())
}

/// Those of the days that were closed or locked before the time given with each.
pub(super) async fn closed(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    days: &[DayAt],
) -> Result<HashSet<(Uuid, Date)>, sqlx::Error> {
    let mut closed = found(tx, WORKPLACE_CLOSED_SQL, org, days).await?;
    let locks = payroll_locks_by_day(tx, org, days).await?;
    closed.extend(locks.into_iter().map(|l| (l.employee, l.day)));
    Ok(closed)
}

/// Those of the days whose record, made at the time given with each, is in a current close.
pub(super) async fn taken_in(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    records: &[DayAt],
) -> Result<HashSet<(Uuid, Date)>, sqlx::Error> {
    found(tx, TAKEN_IN_SQL, org, records).await
}
