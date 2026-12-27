// SPDX-License-Identifier: LicenseRef-Proprietary
//! The days on which overtime was approved for minutes that no record holds: pay is due for those,
//! however few they are and before the planned start too.

use std::collections::{HashMap, HashSet};

use console_attendance_domain::records::Minutes;
use console_attendance_domain::schedule::Window;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

const APPROVED_SQL: &str = "SELECT a.employee_id, a.work_date, a.from_minutes, a.to_minutes \
   FROM unnest($2::uuid[], $3::date[]) d(employee_id, day) \
   JOIN attendance_overtime_approvals a ON a.org_id = $1 AND a.employee_id = d.employee_id AND a.work_date = d.day \
   WHERE a.decision_kind IN ('PRIOR_APPROVED', 'POST_APPROVED') AND a.cancels_id IS NULL \
     AND NOT EXISTS (SELECT 1 FROM attendance_overtime_approvals c WHERE c.org_id = a.org_id AND c.cancels_id = a.id)";

/// Those of the days with an approval in force for some of the minutes given with each.
pub(super) async fn approved(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    days: Vec<((Uuid, Date), Minutes)>,
) -> Result<HashSet<(Uuid, Date)>, sqlx::Error> {
    if days.is_empty() {
        return Ok(HashSet::new());
    }
    let windows: Vec<(Uuid, Date, i32, i32)> = sqlx::query_as(APPROVED_SQL)
        .bind(org)
        .bind(days.iter().map(|d| d.0.0).collect::<Vec<_>>())
        .bind(days.iter().map(|d| d.0.1).collect::<Vec<_>>())
        .fetch_all(tx.as_mut())
        .await?;
    let days: HashMap<_, _> = days.into_iter().collect();
    let covers = |&(person, day, start, end): &(Uuid, Date, i32, i32)| {
        let window = u16::try_from(start).ok().zip(u16::try_from(end).ok());
        let window = window.map(|(start, end)| Minutes::window(Window { start, end }));
        let left_out = days.get(&(person, day)).zip(window);
        left_out.is_some_and(|(left_out, window)| left_out.and(window).count() > 0)
    };
    let found = windows.iter().filter(|window| covers(window));
    Ok(found.map(|&(person, day, ..)| (person, day)).collect())
}
