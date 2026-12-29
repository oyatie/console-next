// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which payroll locks cover the days of some employees.
use sqlx::{Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

/// A payroll lock over one day of an employee.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayLock {
    pub employee: Uuid,
    pub day: Date,
    pub lock: Uuid,
    pub locked_at: OffsetDateTime,
    pub in_force: bool,
}

/// For the days `(employee, day, before)` that a payroll lock made before `before` covers, of the
/// company or of the pay group the employee was in then: one such lock each, one in force first and
/// then the company's.
///
/// A look-up, not a gate: it takes no period key, so a lock made at the same moment may not show.
pub async fn payroll_locks_by_day(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    days: &[(Uuid, Date, OffsetDateTime)],
) -> Result<Vec<DayLock>, sqlx::Error> {
    let rows: Vec<(Uuid, Date, Uuid, OffsetDateTime, bool)> = sqlx::query_as(
        "SELECT DISTINCT ON (d.employee_id, d.day) d.employee_id, d.day, l.id, l.locked_at, period_lock_effective(l) \
         FROM unnest($2::uuid[], $3::date[], $4::timestamptz[]) d(employee_id, day, before) \
         JOIN period_locks l ON l.org_id = $1 AND l.domain = 'payroll' \
           AND d.day BETWEEN l.period_start AND l.period_end AND l.locked_at < d.before \
         WHERE l.pay_group_id IS NULL OR l.pay_group_id IN (SELECT employee_pay_groups_on($1, d.employee_id, d.day)) \
         ORDER BY d.employee_id, d.day, period_lock_effective(l) DESC, l.pay_group_id IS NULL DESC, l.locked_at DESC",
    )
    .bind(org)
    .bind(days.iter().map(|d| d.0).collect::<Vec<_>>())
    .bind(days.iter().map(|d| d.1).collect::<Vec<_>>())
    .bind(days.iter().map(|d| d.2).collect::<Vec<_>>())
    .fetch_all(tx.as_mut())
    .await?;
    let lock = |(employee, day, lock, locked_at, in_force)| DayLock {
        employee,
        day,
        lock,
        locked_at,
        in_force,
    };
    Ok(rows.into_iter().map(lock).collect())
}
