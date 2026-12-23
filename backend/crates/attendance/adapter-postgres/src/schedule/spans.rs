// SPDX-License-Identifier: LicenseRef-Proprietary
//! What people's schedules ask of them on a run of days, for the leave that charges those days.
use console_attendance_domain::schedule::DayKind;
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};
use uuid::Uuid;

use super::ScheduleStoreError;
use super::org::{load_org, load_roster};
use super::universe::Universe;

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
    let mut spans = Vec::new();
    for asked in asked {
        spans.push(span(tx, &universe, *asked).await?);
    }
    Ok(spans)
}

/// shortcut: one roster read per person and day; read a day for everyone at once when a page of
/// requests gets slow.
async fn span(
    tx: &mut Transaction<'_, Postgres>,
    universe: &Universe,
    (employee, first, last): (Uuid, Date, Date),
) -> Result<Option<EmployeeScheduleSpan>, ScheduleStoreError> {
    let exit_on: Option<Date> = sqlx::query_scalar("SELECT exit_on FROM employees WHERE id = $1")
        .bind(employee)
        .fetch_optional(tx.as_mut())
        .await?
        .flatten();
    let mut days = Vec::new();
    let mut date = first;
    while date <= exit_on.map_or(last, |exit| exit.min(last)) {
        let Some(person) = load_roster(tx, date, Some(employee)).await?.pop() else {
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
