// SPDX-License-Identifier: LicenseRef-Proprietary
//! Approved leave of half a day: the person still owes a record for the half worked, but the
//! other half is no late arrival and no early leave, and is not still to come.

use std::collections::HashMap;

use console_attendance_domain::records::{HalfLeave, Recognition};
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

// Leave from before the half was recorded names none, so nothing says which end of the day it was.
const HALF_LEAVE_SQL: &str = "SELECT DISTINCT subject_employee_id, start_date, partial_day_period FROM leave_requests \
     WHERE org_id = $1 AND subject_employee_id = ANY($2) AND status IN ('approved','APPROVED') \
       AND leave_type = 'half_day' AND partial_day_period IS NOT NULL AND start_date BETWEEN $3 AND $4 \
     ORDER BY start_date, partial_day_period";

/// The half of approved leave by person and day. A day with both halves off is a full day of leave
/// (`off_work`), so it holds none.
pub(crate) async fn half_leave(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    first: Date,
    last: Date,
    people: &[Uuid],
) -> Result<HashMap<(Uuid, Date), Vec<HalfLeave>>, sqlx::Error> {
    let rows = sqlx::query_as::<_, (Uuid, Date, String)>(HALF_LEAVE_SQL)
        .bind(org)
        .bind(people)
        .bind(first)
        .bind(last)
        .fetch_all(tx.as_mut())
        .await?;
    let mut days = HashMap::<_, Vec<_>>::new();
    for (person, date, half) in rows {
        let half = if half == "am" {
            HalfLeave::Am
        } else {
            HalfLeave::Pm
        };
        days.entry((person, date)).or_default().push(half);
    }
    days.retain(|_, halves| halves.len() == 1);
    Ok(days)
}

/// The scheduled minutes the halves cover.
pub(crate) fn covered(halves: &[HalfLeave], scheduled: u32) -> u32 {
    halves.iter().map(|_| scheduled / 2).sum()
}

/// Takes each half out of the minutes missing at its own end of the day, then out of those
/// missing between the first and the last minute worked.
pub(crate) fn excuse(halves: &[HalfLeave], scheduled: u32, rec: &mut Recognition) {
    for half in halves {
        let mut left = scheduled / 2;
        let end = match half {
            HalfLeave::Am => &mut rec.late_in,
            HalfLeave::Pm => &mut rec.early_out,
        };
        for missing in [end, &mut rec.away] {
            let excused = left.min(*missing);
            *missing -= excused;
            left -= excused;
        }
    }
}
