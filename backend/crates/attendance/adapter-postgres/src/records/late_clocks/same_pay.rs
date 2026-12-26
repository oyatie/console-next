// SPDX-License-Identifier: LicenseRef-Proprietary
//! What fixed monthly pay holds of a day without a record. All of its schedule, so that a day clocked
//! as scheduled owes nothing, or the half worked beside half a day of leave. Pay by the hour or day
//! holds none of it, and on a day of leave the person worked beside it.

use std::collections::HashMap;

use console_platform_db::wage_unit_on;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use crate::records::off_work::leaves_of_absence;
use crate::schedule::ScheduleStoreError;

const MONTHLY_SQL: &str = concat!(
    "SELECT d.employee_id, d.day, (SELECT GREATEST(0, 2 - COALESCE(sum(CASE l.leave_type WHEN 'half_day' THEN 1 ELSE 2 END), 0))::int \
       FROM leave_requests l WHERE l.org_id = $1 AND l.subject_employee_id = d.employee_id \
       AND l.status IN ('approved', 'APPROVED') AND d.day BETWEEN l.start_date AND l.end_date) \
     FROM unnest($2::uuid[], $3::date[]) d(employee_id, day) WHERE ",
    wage_unit_on!("$1", "d.employee_id", "d.day"),
    " IN ('MONTHLY', 'ANNUAL')"
);

/// How many halves of its schedule fixed monthly pay holds, of those of `days` of which it holds any.
pub(super) async fn halves_paid(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    days: Vec<(Uuid, Date)>,
) -> Result<HashMap<(Uuid, Date), u32>, ScheduleStoreError> {
    let (people, dates): (Vec<_>, Vec<_>) = days.into_iter().unzip();
    let Some((first, last)) = dates.iter().copied().min().zip(dates.iter().copied().max()) else {
        return Ok(HashMap::new());
    };
    let monthly: Vec<(Uuid, Date, i32)> = sqlx::query_as(MONTHLY_SQL)
        .bind(org)
        .bind(&people)
        .bind(&dates)
        .fetch_all(tx.as_mut())
        .await?;
    let away = leaves_of_absence(tx, org, first, last, &people).await?;
    let held = monthly.into_iter().filter_map(|(person, day, halves)| {
        let day = Some((person, day)).filter(|day| !away.contains_key(day))?;
        Some((day, u32::try_from(halves).ok()?))
    });
    Ok(held.collect())
}
