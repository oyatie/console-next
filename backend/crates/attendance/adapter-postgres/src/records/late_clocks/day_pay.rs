// SPDX-License-Identifier: LicenseRef-Proprietary
//! How the person is paid for a day without a record, and what of it is leave.

use std::collections::HashMap;

use console_platform_db::wage_unit_on;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::one_day::DayPay;
use crate::records::off_work::leaves_of_absence;
use crate::schedule::ScheduleStoreError;

const PAY_SQL: &str = concat!(
    "SELECT d.employee_id, d.day, COALESCE(",
    wage_unit_on!("$1", "d.employee_id", "d.day"),
    " IN ('MONTHLY', 'ANNUAL'), false), \
     (SELECT LEAST(2, COALESCE(sum(CASE l.leave_type WHEN 'annual' THEN 2 WHEN 'half_day' THEN 1 ELSE 0 END), 0))::int \
       FROM leave_requests l WHERE l.org_id = $1 AND l.subject_employee_id = d.employee_id \
       AND l.status IN ('approved', 'APPROVED') AND d.day BETWEEN l.start_date AND l.end_date) \
     FROM unnest($2::uuid[], $3::date[]) d(employee_id, day)"
);

pub(super) async fn day_pay(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    days: Vec<(Uuid, Date)>,
) -> Result<HashMap<(Uuid, Date), DayPay>, ScheduleStoreError> {
    let (people, dates): (Vec<_>, Vec<_>) = days.into_iter().unzip();
    let Some((first, last)) = dates.iter().copied().min().zip(dates.iter().copied().max()) else {
        return Ok(HashMap::new());
    };
    let rows: Vec<(Uuid, Date, bool, i32)> = sqlx::query_as(PAY_SQL)
        .bind(org)
        .bind(&people)
        .bind(&dates)
        .fetch_all(tx.as_mut())
        .await?;
    let away = leaves_of_absence(tx, org, first, last, &people).await?;
    let pay = rows.into_iter().map(|(person, day, by_month, leave)| {
        let day = (person, day);
        let leave = if away.contains_key(&day) {
            2
        } else {
            u32::try_from(leave).unwrap_or(0)
        };
        (day, DayPay { by_month, leave })
    });
    Ok(pay.collect())
}
