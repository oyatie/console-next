// SPDX-License-Identifier: LicenseRef-Proprietary
//! The payroll period lock a close stands on, over the run's attendance period: the union of
//! effective payroll locks, tenant-wide or the run's pay group's. Workplace attendance closes
//! make no lock, so where only they close the period, a pay-group run's close makes the pay
//! group's own lock for the days nothing locks.
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::LifecycleError;

/// The run's attendance period: the variable period, else the run period.
pub(super) async fn attendance_period(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<(Date, Date), LifecycleError> {
    Ok(sqlx::query_as(
        "SELECT COALESCE(variable_period_start, period_start), COALESCE(variable_period_end, period_end) \
         FROM payroll_draft_runs WHERE id = $1",
    )
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?)
}

/// The runs of consecutive days of `period` that no effective payroll lock of the tenant or of
/// `group` covers, first to last, each as its first and last day.
pub(super) async fn uncovered(
    tx: &mut Transaction<'_, Postgres>,
    group: Option<Uuid>,
    (first, last): (Date, Date),
) -> Result<Vec<(Date, Date)>, LifecycleError> {
    Ok(sqlx::query_as(
        "SELECT min(day), max(day) FROM (SELECT d::date AS day, \
           d::date - (row_number() OVER (ORDER BY d))::int AS run \
         FROM generate_series($1::date, $2::date, interval '1 day') d \
         WHERE NOT EXISTS (SELECT 1 FROM period_locks \
           WHERE domain = 'payroll' AND period_lock_effective(period_locks) \
             AND (pay_group_id IS NULL OR pay_group_id = $3) \
             AND period_start <= d::date AND period_end >= d::date)) days \
         GROUP BY run ORDER BY 1",
    )
    .bind(first)
    .bind(last)
    .bind(group)
    .fetch_all(tx.as_mut())
    .await?)
}

/// `period_uncovered:{first}:{last}`, with `:{first}:{last}` for each further run of days.
pub(super) fn uncovered_note(gaps: &[(Date, Date)]) -> Option<String> {
    (!gaps.is_empty()).then(|| {
        gaps.iter()
            .fold("period_uncovered".to_owned(), |note, (start, end)| {
                format!("{note}:{start}:{end}")
            })
    })
}

/// Whether attendance closes, of the company or of workplaces, hold every month of each of
/// `spans`: a lock is made only over attendance that was closed, never over imported figures
/// alone.
pub(super) async fn closed(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    spans: &[(Date, Date)],
) -> Result<bool, LifecycleError> {
    for &(start, end) in spans {
        let held: bool = sqlx::query_scalar(
            "SELECT NOT EXISTS (SELECT 1 FROM generate_series(date_trunc('month', $2::date), $3::date, interval '1 month') m \
             WHERE NOT EXISTS (SELECT 1 FROM attendance_month_closes c JOIN payroll_draft_runs r ON r.org_id = c.org_id \
               WHERE r.id = $1 AND c.month = m::date))",
        )
        .bind(run_id)
        .bind(start)
        .bind(end)
        .fetch_one(tx.as_mut())
        .await?;
        if !held {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Locks each run of days of the attendance period nothing locks yet, for the run's pay group.
pub(super) async fn lock_uncovered_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    group: Uuid,
    actor: Uuid,
) -> Result<(), LifecycleError> {
    let period = attendance_period(tx, run_id).await?;
    for (start, end) in uncovered(tx, Some(group), period).await? {
        sqlx::query(
            "INSERT INTO period_locks (org_id, domain, pay_group_id, period_start, period_end, reason, locked_by) \
             SELECT org_id, 'payroll', $2, $3, $4, 'payroll attendance close', $5 FROM payroll_draft_runs WHERE id = $1",
        )
        .bind(run_id)
        .bind(group)
        .bind(start)
        .bind(end)
        .bind(actor)
        .execute(tx.as_mut())
        .await?;
    }
    Ok(())
}

/// The months of `first..=last`, as `YYYY-MM` joined by commas.
pub(super) fn months_of(first: Date, last: Date) -> String {
    let mut months = Vec::new();
    let mut month = first.replace_day(1).unwrap_or(first);
    while month <= last {
        months.push(format!(
            "{:04}-{:02}",
            month.year(),
            u8::from(month.month())
        ));
        month = month
            .replace_day(28)
            .map(|d| d + time::Duration::days(4))
            .and_then(|d| d.replace_day(1))
            .unwrap_or(last + time::Duration::days(1));
    }
    months.join(",")
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    #[test]
    fn the_note_names_each_run_of_uncovered_days() {
        assert_eq!(super::uncovered_note(&[]), None);
        assert_eq!(
            super::uncovered_note(&[
                (date!(2026 - 05 - 16), date!(2026 - 05 - 19)),
                (date!(2026 - 05 - 26), date!(2026 - 06 - 15)),
            ])
            .as_deref(),
            Some("period_uncovered:2026-05-16:2026-05-19:2026-05-26:2026-06-15")
        );
    }

    #[test]
    fn months_of_names_each_month_of_a_period_that_straddles_two() {
        assert_eq!(
            super::months_of(date!(2026 - 05 - 16), date!(2026 - 06 - 15)),
            "2026-05,2026-06"
        );
        assert_eq!(
            super::months_of(date!(2026 - 06 - 01), date!(2026 - 06 - 30)),
            "2026-06"
        );
    }
}
