// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a change to the last days of a month does to the month after it: the weekly limit
//! counts them toward the week the 1st falls in, so a next month already closed holds
//! overtime that no longer follows from the records.

use console_attendance_domain::records::RECOGNITION_RULE_V2;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::roster::load_members;
use crate::schedule::ScheduleStoreError;
use crate::schedule::org::load_org;
use crate::schedule::universe::Universe;

/// Retires the snapshot of the month after any of `days`, each a person and a date whose
/// worked time changed, that holds the rest of that date's week. Payroll then takes the closed
/// month again, and refuses a decision on a run that read the retired one until the run is
/// recalculated. The caller holds the locks of [`lock_months`](crate::schedule::lock_months).
pub(crate) async fn retire_next_month(
    tx: &mut Transaction<'_, Postgres>,
    days: &[(Uuid, Date)],
) -> Result<(), ScheduleStoreError> {
    let (people, dates): (Vec<Uuid>, Vec<Date>) = days.iter().copied().unzip();
    let held: Vec<(Uuid, Uuid, Date, Date)> = sqlx::query_as(
        "SELECT DISTINCT s.id, c.employee_id, c.work_date, s.month \
         FROM unnest($1::uuid[], $2::date[]) AS c(employee_id, work_date) \
         JOIN attendance_close_snapshots s ON s.month BETWEEN c.work_date + 1 AND c.work_date + 6 \
         JOIN attendance_close_snapshot_days d ON d.org_id = s.org_id AND d.snapshot_id = s.id \
              AND d.employee_id = c.employee_id \
         WHERE s.superseded_at IS NULL AND s.rule_version = $3",
    )
    .bind(&people)
    .bind(&dates)
    .bind(RECOGNITION_RULE_V2)
    .fetch_all(tx.as_mut())
    .await?;
    let (Some(first), Some(last)) = (
        held.iter().map(|h| h.2).min(),
        held.iter().map(|h| h.3).max(),
    ) else {
        return Ok(());
    };
    let org = load_org(tx).await?;
    let u = Universe::load(tx, org, (first.year(), last.year())).await?;
    let members = load_members(tx, first, last, Some(&people)).await?;
    let stale: Vec<Uuid> = held
        .into_iter()
        .filter(|(_, person, date, month)| {
            members
                .iter()
                .find(|m| m.id == *person)
                .and_then(|m| m.on(*month))
                .is_some_and(|p| u.week_start(&p, *month) <= *date)
        })
        .map(|(snapshot, ..)| snapshot)
        .collect();
    sqlx::query("UPDATE attendance_close_snapshots SET superseded_at = now() WHERE id = ANY($1)")
        .bind(&stale)
        .execute(tx.as_mut())
        .await?;
    Ok(())
}
