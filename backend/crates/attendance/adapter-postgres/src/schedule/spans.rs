// SPDX-License-Identifier: LicenseRef-Proprietary
//! What people's schedules ask of them on a run of days, for the leave that charges those days.
use std::collections::HashMap;

use console_attendance_domain::schedule::DayKind;
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};
use uuid::Uuid;

use super::ScheduleStoreError;
use super::moves::{Move, load_moves};
use super::org::{load_org, roster_on};
use super::universe::{Universe, today_kst};

#[derive(Debug, Clone)]
pub struct ScheduleDaySummary {
    pub date: Date,
    pub kind: DayKind,
    pub minutes: u16,
    pub layer_id: Option<Uuid>,
}

#[derive(Debug, Clone)]
pub struct EmployeeScheduleSpan {
    pub holidays_loaded: bool,
    pub days: Vec<ScheduleDaySummary>,
}

/// A person's last day of work. An exit confirmed for a day still ahead ends their placement at once and
/// their employment only after that day.
const LAST_DAY_SQL: &str = "SELECT COALESCE(e.exit_on, (SELECT min(entity_try_iso_date(l.effective_date)) \
       FROM employee_lifecycle_events l WHERE l.org_id = e.org_id AND l.employee_id = e.id \
        AND l.event_type IN ('TERMINATE', 'OFFBOARD') AND l.state = 'SCHEDULED')) \
     FROM employees e WHERE e.id = $1";

/// Per-day schedule obligations and holiday flags of each employee over their `(first, last)` days,
/// `None` where one is on no roster. The days end with the person's last day of work.
///
/// # Errors
/// A failed read.
pub async fn employee_schedule_spans_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    asked: &[(Uuid, Date, Date)],
) -> Result<Vec<Option<EmployeeScheduleSpan>>, ScheduleStoreError> {
    let (Some(first), Some(last)) = (
        asked.iter().map(|(_, first, _)| first.year()).min(),
        asked.iter().map(|(_, _, last)| last.year()).max(),
    ) else {
        return Ok(Vec::new());
    };
    let org = load_org(tx).await?;
    let universe = Universe::load(tx, org, (first, last)).await?;
    let people: Vec<Uuid> = asked.iter().map(|(employee, _, _)| *employee).collect();
    let moves = load_moves(tx, today_kst(), Some(&people)).await?;
    let mut spans = Vec::new();
    for asked in asked {
        spans.push(span(tx, &universe, &moves, *asked).await?);
    }
    Ok(spans)
}

/// shortcut: one roster read per person and day; read a day for everyone at once when a page of
/// requests gets slow.
async fn span(
    tx: &mut Transaction<'_, Postgres>,
    universe: &Universe,
    moves: &HashMap<Uuid, Vec<Move>>,
    (employee, first, last): (Uuid, Date, Date),
) -> Result<Option<EmployeeScheduleSpan>, ScheduleStoreError> {
    let last_day: Option<Date> = sqlx::query_scalar(LAST_DAY_SQL)
        .bind(employee)
        .fetch_optional(tx.as_mut())
        .await?
        .flatten();
    let mut days = Vec::new();
    let mut date = first;
    while date <= last_day.map_or(last, |day| day.min(last)) {
        let Some(person) = roster_on(tx, date, Some(employee), moves).await?.pop() else {
            return Ok(None);
        };
        let refs = universe.layers_for(&person);
        let (layer, plan) = universe.day(&person, &refs, date);
        days.push(ScheduleDaySummary {
            date,
            kind: plan.kind,
            minutes: plan.shift.as_ref().map_or(0, |shift| shift.minutes()),
            layer_id: layer.map(|layer| layer.id),
        });
        date += Duration::days(1);
    }
    Ok(Some(EmployeeScheduleSpan {
        holidays_loaded: (first.year()..=last.year()).all(|year| universe.holidays_loaded(year)),
        days,
    }))
}
