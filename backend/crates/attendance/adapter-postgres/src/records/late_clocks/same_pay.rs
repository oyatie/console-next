// SPDX-License-Identifier: LicenseRef-Proprietary
//! The days that owe nothing when they are clocked as scheduled. Monthly pay already holds such a
//! day. Pay by the hour or day does not, and on a day of leave the person worked beside it.

use std::collections::HashSet;

use console_platform_db::wage_unit_on;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use crate::records::off_work::leaves_of_absence;
use crate::schedule::ScheduleStoreError;

const MONTHLY_SQL: &str = concat!(
    "SELECT d.employee_id, d.day FROM unnest($2::uuid[], $3::date[]) d(employee_id, day) WHERE ",
    wage_unit_on!("$1", "d.employee_id", "d.day"),
    " IN ('MONTHLY', 'ANNUAL') \
     AND NOT EXISTS (SELECT 1 FROM leave_requests l WHERE l.org_id = $1 AND l.subject_employee_id = d.employee_id \
       AND l.status IN ('approved', 'APPROVED') AND d.day BETWEEN l.start_date AND l.end_date)"
);

/// Those of `days` on which the person is paid by the month and has no leave of any kind.
///
/// shortcut: leave of half a day counts like leave of the whole day, so all that was worked beside it is
/// named as in no pay. Read the half here if the total misleads.
pub(super) async fn same_pay(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    days: Vec<(Uuid, Date)>,
) -> Result<HashSet<(Uuid, Date)>, ScheduleStoreError> {
    let (people, dates): (Vec<_>, Vec<_>) = days.into_iter().unzip();
    let Some((first, last)) = dates.iter().copied().min().zip(dates.iter().copied().max()) else {
        return Ok(HashSet::new());
    };
    let monthly: Vec<(Uuid, Date)> = sqlx::query_as(MONTHLY_SQL)
        .bind(org)
        .bind(&people)
        .bind(&dates)
        .fetch_all(tx.as_mut())
        .await?;
    let away = leaves_of_absence(tx, org, first, last, &people).await?;
    let same = monthly.into_iter().filter(|day| !away.contains_key(day));
    Ok(same.collect())
}
