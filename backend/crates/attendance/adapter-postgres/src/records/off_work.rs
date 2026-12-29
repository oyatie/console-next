// SPDX-License-Identifier: LicenseRef-Proprietary
//! Person-days a person is off work by a full day of approved annual leave or a leave of absence: nothing is owed to the
//! attendance record on them, so a missing record there is no gap. The grid and the day read say why, and the month
//! close does not wait for a record. A leave of absence owes no schedule either, so its days carry no missing-schedule
//! mark unless time is recorded on them, which still needs a schedule to judge it. The day board counts a day of annual leave with the days off and leaves a person on a leave of absence out of
//! its head count.

use std::collections::{HashMap, HashSet};

use console_attendance_domain::records::OffWork;
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};
use uuid::Uuid;

use super::day::owes_schedule;
use crate::schedule::ScheduleStoreError;

// A half day still owes a record for the half worked, so only a whole day of leave counts: a full day, or the
// morning and the afternoon of one day.
const LEAVE_SQL: &str = "SELECT subject_employee_id, start_date, end_date FROM leave_requests \
     WHERE org_id = $1 AND subject_employee_id = ANY($2) AND status IN ('approved','APPROVED') \
       AND leave_type = 'annual' AND start_date <= $4 AND end_date >= $3 \
     UNION ALL \
     SELECT subject_employee_id, start_date, start_date FROM leave_requests \
     WHERE org_id = $1 AND subject_employee_id = ANY($2) AND status IN ('approved','APPROVED') \
       AND leave_type = 'half_day' AND start_date BETWEEN $3 AND $4 \
     GROUP BY subject_employee_id, start_date HAVING count(DISTINCT partial_day_period) = 2";
// Leaves of absence and returns, applied or still ahead (a SCHEDULED event is always dated after today), so a planned
// start or return already decides its days; a cancelled or failed one never does, and a void that stands takes its
// event back. An exit needs no event here: the roster stops placing the person after the exit date.
const ABSENCE_SQL: &str = "SELECT l.employee_id, l.event_type, entity_try_iso_date(l.effective_date) AS on_date \
     FROM employee_lifecycle_events l \
     WHERE l.org_id = $1 AND l.employee_id = ANY($2) AND l.state IN ('APPLIED', 'SCHEDULED') \
       AND l.event_type IN ('LEAVE_OF_ABSENCE', 'RETURN_FROM_LEAVE') \
       AND entity_try_iso_date(l.effective_date) IS NOT NULL \
       AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events v WHERE v.org_id = l.org_id \
         AND v.voids_event_id = l.id AND v.state NOT IN ('CANCELLED', 'APPLY_FAILED')) \
     ORDER BY l.employee_id, on_date, l.created_at, l.id";

/// The people of `people` who owe no schedule on `date`, by [`owes_schedule`].
pub(crate) async fn owing_no_schedule(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    date: Date,
    people: &[Uuid],
) -> Result<HashSet<Uuid>, ScheduleStoreError> {
    let away = off_work(tx, org, date, date, people).await?;
    if away.is_empty() {
        return Ok(HashSet::new());
    }
    let entries = super::entries::current(tx, date, date, Some(people)).await?;
    Ok(away
        .into_iter()
        .filter(|(day, why)| !owes_schedule(Some(*why), entries.get(day)))
        .map(|((person, _), _)| person)
        .collect())
}

pub(crate) async fn off_work(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    first: Date,
    last: Date,
    people: &[Uuid],
) -> Result<HashMap<(Uuid, Date), OffWork>, ScheduleStoreError> {
    let mut days = HashMap::new();
    let leave = sqlx::query_as::<_, (Uuid, Date, Date)>(LEAVE_SQL)
        .persistent(false)
        .bind(org)
        .bind(people)
        .bind(first)
        .bind(last)
        .fetch_all(tx.as_mut())
        .await?;
    for (person, from, to) in leave {
        add(
            &mut days,
            person,
            from.max(first),
            to.min(last),
            OffWork::AnnualLeave,
        );
    }
    // A leave of absence names the day over any annual leave taken within it.
    days.extend(leaves_of_absence(tx, org, first, last, people).await?);
    Ok(days)
}

/// Those of [`off_work`] that are on a leave of absence.
pub(crate) async fn leaves_of_absence(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    first: Date,
    last: Date,
    people: &[Uuid],
) -> Result<HashMap<(Uuid, Date), OffWork>, ScheduleStoreError> {
    let events = sqlx::query_as::<_, (Uuid, String, Date)>(ABSENCE_SQL)
        .bind(org)
        .bind(people)
        .fetch_all(tx.as_mut())
        .await?;
    let mut days = HashMap::new();
    absences(&mut days, &events, first, last);
    Ok(days)
}

/// Events in date order per person: a leave of absence runs from its date until the day before the return that ends
/// it, and stays open while no return has been recorded.
fn absences(
    days: &mut HashMap<(Uuid, Date), OffWork>,
    events: &[(Uuid, String, Date)],
    first: Date,
    last: Date,
) {
    let mut open: Option<(Uuid, Date)> = None;
    for (person, kind, on) in events {
        if let Some((who, from)) = open
            && (who != *person || kind != "LEAVE_OF_ABSENCE")
        {
            let until = if who == *person {
                *on - Duration::days(1)
            } else {
                last
            };
            add(
                days,
                who,
                from.max(first),
                until.min(last),
                OffWork::LeaveOfAbsence,
            );
            open = None;
        }
        if kind == "LEAVE_OF_ABSENCE" && open.is_none() {
            open = Some((*person, *on));
        }
    }
    if let Some((who, from)) = open {
        add(days, who, from.max(first), last, OffWork::LeaveOfAbsence);
    }
}

fn add(
    days: &mut HashMap<(Uuid, Date), OffWork>,
    person: Uuid,
    from: Date,
    to: Date,
    why: OffWork,
) {
    let mut day = from;
    while day <= to {
        days.insert((person, day), why);
        day += Duration::days(1);
    }
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;

    #[test]
    fn a_leave_of_absence_runs_to_the_day_before_its_return_or_stays_open() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let (first, last) = (date!(2026 - 10 - 01), date!(2026 - 10 - 31));
        let event = |who, kind: &str, on| (who, kind.to_owned(), on);
        let mut days = HashMap::new();
        absences(
            &mut days,
            &[
                event(a, "LEAVE_OF_ABSENCE", date!(2026 - 09 - 20)),
                event(a, "RETURN_FROM_LEAVE", date!(2026 - 10 - 03)),
                event(a, "LEAVE_OF_ABSENCE", date!(2026 - 10 - 30)),
                event(b, "RETURN_FROM_LEAVE", date!(2026 - 10 - 05)),
                event(b, "LEAVE_OF_ABSENCE", date!(2026 - 10 - 29)),
            ],
            first,
            last,
        );
        assert!(days.values().all(|w| *w == OffWork::LeaveOfAbsence));
        let mut got: Vec<_> = days.into_keys().collect();
        got.sort();
        assert_eq!(
            got,
            [
                (a, date!(2026 - 10 - 01)),
                (a, date!(2026 - 10 - 02)),
                (a, date!(2026 - 10 - 30)),
                (a, date!(2026 - 10 - 31)),
                (b, date!(2026 - 10 - 29)),
                (b, date!(2026 - 10 - 30)),
                (b, date!(2026 - 10 - 31)),
            ]
        );
    }
}
