// SPDX-License-Identifier: LicenseRef-Proprietary
//! How many people work on each day of a scope's month, and which hours. The scope's own schedule
//! does not say: a team, a crew or a person below it may have another, or the only one.

use console_attendance_application::CallerScope;
use console_attendance_application::schedule::{ScheduleCalendar, ShiftPeople};
use console_attendance_domain::schedule::{DayKind, LayerRef};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::ScheduleStoreError;
use super::preview::{reach, visible};
use super::universe::Universe;
use crate::records::off_work::off_work;
use crate::records::roster::load_unnamed;

/// Whoever is placed at the workplace, or in the company, on some day from `$1` through `$2`.
const PLACED_SQL: &str = "SELECT DISTINCT employee_id FROM employment_assignments \
     WHERE superseded_at IS NULL AND valid_from <= $2 AND (valid_to IS NULL OR valid_to > $1) \
       AND CASE WHEN $3::uuid IS NULL THEN legal_entity_id = $4 ELSE workplace_id = $3 END";

/// Counts, for every day of the scope's calendar, those who work by the schedule that decides
/// for them and are not off. A day on which nobody has a schedule keeps no count.
pub(super) async fn count_working(
    tx: &mut Transaction<'_, Postgres>,
    u: &Universe,
    caller: &CallerScope,
    calendar: &mut ScheduleCalendar,
) -> Result<(), ScheduleStoreError> {
    let (level, id) = (calendar.scope_kind, calendar.scope_id);
    let (Some(place), Some(first), Some(last)) = (
        u.stand_in(level, id),
        calendar.days.first().map(|d| d.date),
        calendar.days.last().map(|d| d.date),
    ) else {
        return Ok(());
    };
    let ids: Vec<Uuid> = sqlx::query_scalar(PLACED_SQL)
        .bind(first)
        .bind(last)
        .bind(place.workplace_id)
        .bind(place.legal_entity_id)
        .fetch_all(tx.as_mut())
        .await?;
    let members = load_unnamed(tx, first, last, Some(&ids)).await?;
    let away = off_work(tx, caller.org_id, first, last, &ids).await?;
    for member in &members {
        // The levels that reach somebody change only with their place.
        let mut held: Option<([Option<Uuid>; 4], Vec<LayerRef>)> = None;
        for day in &mut calendar.days {
            let Some(p) = member.on(day.date) else {
                continue;
            };
            if reach(u, &p, level, id).is_none() || !visible(caller, u, &p) {
                continue;
            }
            let place = [p.legal_entity_id, p.workplace_id, p.unit, p.crew];
            let (_, refs) = match held.take() {
                Some(before) if before.0 == place => held.insert(before),
                _ => held.insert((place, u.layers_for(&p))),
            };
            let (Some(_), plan) = u.day(&p, refs, day.date) else {
                continue;
            };
            let working = day.working.get_or_insert(0);
            if let Some(shift) = plan.shift
                && (plan.kind == DayKind::Work || plan.holiday_work)
                && !away.contains_key(&(p.id, day.date))
            {
                *working += 1;
                add(&mut day.shifts, shift.start, shift.end);
            }
        }
    }
    Ok(())
}

/// One more person at work in these hours.
fn add(shifts: &mut Vec<ShiftPeople>, start: u16, end: u16) {
    match shifts.binary_search_by_key(&(start, end), |s| (s.start, s.end)) {
        Ok(at) => shifts[at].people += 1,
        Err(at) => shifts.insert(
            at,
            ShiftPeople {
                start,
                end,
                people: 1,
            },
        ),
    }
}
