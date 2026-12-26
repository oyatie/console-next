// SPDX-License-Identifier: LicenseRef-Proprietary
//! What each day was planned as at the close. An earlier release froze a holiday's planned shift
//! as no minutes at all, and a closed month's schedule cannot change, so it still says them.
use console_attendance_domain::records::scheduled;
use console_attendance_domain::schedule::DayPlan;
use sqlx::{Postgres, Transaction};
use std::collections::{BTreeSet, HashMap};
use time::Date;
use uuid::Uuid;

use super::super::roster::load_members;
use crate::schedule::ScheduleStoreError;
use crate::schedule::org::load_org;
use crate::schedule::universe::Universe;

/// The minutes of the day's shift, on a holiday too.
pub(super) fn planned(plan: &DayPlan) -> u32 {
    plan.shift.as_ref().map_or(0, |s| scheduled(s).count())
}

/// Fills in what the holidays of `first..=last` without a record were planned as, where the
/// release that closed them did not say.
pub async fn fill_planned_minutes(
    tx: &mut Transaction<'_, Postgres>,
    first: Date,
    last: Date,
) -> Result<(), ScheduleStoreError> {
    let unsaid: Vec<(Uuid, Uuid, Date)> = sqlx::query_as(
        "SELECT closed.snapshot_id, closed.employee_id, closed.work_date \
         FROM attendance_close_snapshot_days closed \
         WHERE closed.snapshot_id = ANY(ARRAY(SELECT s.id FROM attendance_close_snapshots s \
                                         WHERE s.month BETWEEN date_trunc('month', $1::date)::date AND $2)) \
           AND closed.planned_minutes IS NULL \
           AND closed.day_kind NOT IN ('WORK', 'WEEKLY_HOLIDAY', 'REST_DAY', 'NO_SCHEDULE') \
           AND closed.entry_kind IS NULL AND closed.off_work IS NULL \
         ORDER BY closed.snapshot_id, closed.employee_id, closed.work_date FOR UPDATE",
    )
    .bind(first)
    .bind(last)
    .fetch_all(tx.as_mut())
    .await?;
    let days = unsaid.iter().map(|row| row.2);
    let (Some(from), Some(to)) = (days.clone().min(), days.max()) else {
        return Ok(());
    };
    let model = load_org(tx).await?;
    let u = Universe::load(tx, model, (from.year(), to.year())).await?;
    let ids: BTreeSet<Uuid> = unsaid.iter().map(|row| row.1).collect();
    let ids: Vec<Uuid> = ids.into_iter().collect();
    let members = load_members(tx, from, to, Some(&ids)).await?;
    let members: HashMap<Uuid, _> = members.iter().map(|m| (m.id, m)).collect();
    let minutes = |who: &Uuid, day: Date| {
        let person = members.get(who)?.on(day)?;
        let (_, plan) = u.day(&person, &u.layers_for(&person), day);
        i32::try_from(planned(&plan)).ok()
    };
    sqlx::query(
        "UPDATE attendance_close_snapshot_days d SET planned_minutes = x.minutes \
         FROM UNNEST($1::uuid[], $2::uuid[], $3::date[], $4::int[]) x(snapshot, employee, day, minutes) \
         WHERE d.snapshot_id = x.snapshot AND d.employee_id = x.employee AND d.work_date = x.day \
           AND d.planned_minutes IS NULL",
    )
    .bind(unsaid.iter().map(|row| row.0).collect::<Vec<_>>())
    .bind(unsaid.iter().map(|row| row.1).collect::<Vec<_>>())
    .bind(unsaid.iter().map(|row| row.2).collect::<Vec<_>>())
    .bind(unsaid.iter().map(|(_, who, day)| minutes(who, *day).unwrap_or(0)).collect::<Vec<_>>())
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
