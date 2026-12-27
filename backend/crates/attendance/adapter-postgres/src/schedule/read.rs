//! Schedule reads: the scope tree, one scope's month, and one's own month.

use console_attendance_application::CallerScope;
use console_attendance_application::schedule::{
    LayerSummary, ScheduleCalendar, ScheduleDay, ShiftRead, StackEntry,
};
use console_attendance_domain::schedule::{DayKind, LayerRef, Level, winner};
use console_kernel_core::OrgId;
use console_platform_db::with_org_conn;
use sqlx::{Postgres, Transaction};
use time::{Date, Duration, Month};
use uuid::Uuid;

use super::layers::scope_name;
use super::moves::load_moves;
use super::org::{Person, load_org, roster_on};
use super::placed::person_near;
use super::preview::authorize_scope;
use super::universe::{StoredLayer, Universe, today_kst};
use super::working::count_working;
use super::{ScheduleStoreError, codes};
use crate::PgAttendanceStore;

pub(super) fn summary(u: &Universe, l: &StoredLayer) -> LayerSummary {
    LayerSummary {
        layer_id: l.id,
        pattern_id: l.pattern_id,
        pattern_name: u
            .patterns
            .get(&l.pattern_id)
            .map(|p| p.name.clone())
            .unwrap_or_default(),
        effective_from: l.from,
        effective_to: l.to,
        version: l.version,
    }
}

/// The layer held at exactly this scope on `date`.
pub(super) fn own_layer(u: &Universe, level: Level, id: Uuid, date: Date) -> Option<&StoredLayer> {
    u.layers
        .iter()
        .filter(|l| {
            l.level == level && l.scope_id == id && l.from <= date && l.to.is_none_or(|t| date < t)
        })
        .max_by_key(|l| (l.from, l.version))
}

pub(crate) fn month_range(month: &str) -> Result<(Date, Date), ScheduleStoreError> {
    let bad = || ScheduleStoreError::Invalid(codes::MONTH_INVALID);
    let (y, m) = month.split_once('-').ok_or_else(bad)?;
    let y: i32 = y.parse().map_err(|_| bad())?;
    let m = m
        .parse::<u8>()
        .ok()
        .and_then(|m| Month::try_from(m).ok())
        .ok_or_else(bad)?;
    let first = Date::from_calendar_date(y, m, 1).map_err(|_| bad())?;
    let next = first
        .checked_add(Duration::days(31))
        .and_then(|d| d.replace_day(1).ok())
        .ok_or_else(bad)?;
    Ok((first, next - Duration::days(1)))
}

pub(crate) fn shift_read(s: &console_attendance_domain::schedule::Shift) -> ShiftRead {
    ShiftRead {
        start: s.start,
        end: s.end,
        breaks: s.breaks.clone(),
        minutes: s.minutes(),
        night_minutes: s.night_minutes(),
    }
}

fn stack(u: &Universe, p: &Person, refs: &[LayerRef], at: Date) -> Vec<StackEntry> {
    let win = winner(refs, at).map(|w| w.id);
    let mut out = Vec::new();
    let mut push = |level: Level, id: Option<Uuid>| {
        let layer = id.and_then(|id| own_layer(u, level, id, at));
        out.push(StackEntry {
            level,
            scope_id: id,
            scope_name: id.map(|id| scope_name(u, level, id, Some(p.name.clone()))),
            wins: layer.is_some_and(|l| Some(l.id) == win),
            layer: layer.map(|l| summary(u, l)),
        });
    };
    if p.id != Uuid::nil() {
        push(Level::Person, Some(p.id));
    }
    if p.crew.is_some() {
        push(Level::Crew, p.crew);
    }
    let chain = p.unit.map(|x| u.org.chain(x)).unwrap_or_default();
    let dept = chain
        .iter()
        .find(|(d, _)| own_layer(u, Level::Department, *d, at).is_some())
        .or(chain.first())
        .map(|(d, _)| *d);
    push(Level::Department, dept);
    push(Level::Workplace, p.workplace_id);
    push(Level::LegalEntity, p.legal_entity_id);
    out
}

/// One scope's month. A person comes with the day they are opened as of: they have a schedule
/// only on the days they work here, and one who starts after the month is told as of the start.
async fn calendar_for(
    tx: &mut Transaction<'_, Postgres>,
    u: &Universe,
    level: Level,
    id: Uuid,
    month: &str,
    person: Option<(Date, Person)>,
) -> Result<ScheduleCalendar, ScheduleStoreError> {
    let (first, last) = month_range(month)?;
    let today = today_kst();
    let at = if (first..=last).contains(&today) {
        today
    } else {
        first
    };
    let base = match &person {
        Some((_, p)) => p.clone(),
        None => u
            .stand_in(level, id)
            .ok_or(ScheduleStoreError::NotFound(codes::SCOPE_NOT_FOUND))?,
    };
    let mut days = Vec::new();
    // The day the order of levels is told for, and whoever the person was then: `at`, else the
    // first day after it, else the last before.
    let mut told: Option<(Date, Person)> = None;
    let moves = load_moves(tx, today, Some(&[id])).await?;
    let mut d = first;
    while d <= last {
        // one roster read per day for a person (31 small reads), so a
        // mid-month relocation shows on its day; batch by assignment range if it shows.
        let there = match &person {
            Some(_) => roster_on(tx, d, Some(id), &moves).await?.pop(),
            None => Some(base.clone()),
        };
        let Some(p) = there else {
            d += Duration::days(1);
            continue;
        };
        let refs = u.layers_for(&p);
        let (w, plan) = u.day(&p, &refs, d);
        days.push(ScheduleDay {
            date: d,
            kind: plan.kind,
            shift: plan.shift.as_ref().map(shift_read),
            slot_code: plan.slot_code,
            holiday_name: plan.holiday_name,
            holiday_work: plan.holiday_work,
            decided_by: w.as_ref().map(|w| w.level),
            layer_id: w.map(|w| w.id),
            working: None,
            shifts: Vec::new(),
        });
        if told.as_ref().is_none_or(|(day, _)| *day < at) {
            told = Some((d, p));
        }
        d += Duration::days(1);
    }
    let (at, then) = told
        .or_else(|| person.filter(|(day, _)| *day > last))
        .ok_or(ScheduleStoreError::NotFound(codes::SCOPE_NOT_FOUND))?;
    let refs = u.layers_for(&then);
    let upcoming = u
        .layers
        .iter()
        .filter(|l| l.from > at && refs.iter().any(|r| r.id == l.id))
        .map(|l| summary(u, l))
        .collect();
    Ok(ScheduleCalendar {
        scope_kind: level,
        scope_id: id,
        scope_name: scope_name(u, level, id, Some(base.name.clone())),
        month: month.to_owned(),
        stack: stack(u, &then, &refs, at),
        upcoming,
        days,
        holidays_loaded: u.holidays_loaded(first.year()),
    })
}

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

impl PgAttendanceStore {
    /// Resolve per-day schedule obligations and holiday flags for one employee
    /// over `[start_date, end_date]` (used by leave charge resolution).
    pub async fn resolve_employee_schedule_span(
        &self,
        org_id: Uuid,
        employee_id: Uuid,
        start_date: Date,
        end_date: Date,
    ) -> Result<Option<EmployeeScheduleSpan>, ScheduleStoreError> {
        if end_date < start_date {
            return Ok(None);
        }
        with_org_conn::<_, _, ScheduleStoreError>(&self.pool, OrgId::from_uuid(org_id), move |tx| {
            Box::pin(async move {
                let org = load_org(tx).await?;
                let u = Universe::load(tx, org, (start_date.year(), end_date.year())).await?;
                let mut holidays_loaded = true;
                for year in start_date.year()..=end_date.year() {
                    if !u.holidays_loaded(year) {
                        holidays_loaded = false;
                        break;
                    }
                }
                let mut days = Vec::new();
                let mut any_placed = false;
                let moves = load_moves(tx, today_kst(), Some(&[employee_id])).await?;
                let mut d = start_date;
                while d <= end_date {
                    let Some(person) = roster_on(tx, d, Some(employee_id), &moves).await?.pop()
                    else {
                        return Ok(None);
                    };
                    any_placed = true;
                    let refs = u.layers_for(&person);
                    let (w, plan) = u.day(&person, &refs, d);
                    let minutes = plan.shift.as_ref().map_or(0, |s| s.minutes());
                    days.push(ScheduleDaySummary {
                        date: d,
                        kind: plan.kind,
                        minutes,
                        layer_id: w.map(|w| w.id),
                    });
                    d += Duration::days(1);
                }
                if !any_placed {
                    return Ok(None);
                }
                Ok(Some(EmployeeScheduleSpan {
                    holidays_loaded,
                    days,
                }))
            })
        })
        .await
    }

    pub async fn schedule_calendar(
        &self,
        caller: &CallerScope,
        level: Level,
        id: Uuid,
        month: String,
    ) -> Result<ScheduleCalendar, ScheduleStoreError> {
        let caller = caller.clone();
        with_org_conn::<_, _, ScheduleStoreError>(
            &self.pool,
            OrgId::from_uuid(caller.org_id),
            move |tx| {
                Box::pin(async move {
                    let (first, _) = month_range(&month)?;
                    let org = load_org(tx).await?;
                    let u = Universe::load(tx, org, (first.year(), first.year())).await?;
                    let person = if level == Level::Person {
                        person_near(tx, id, today_kst().max(first)).await?
                    } else {
                        None
                    };
                    let roster = person.as_ref().map(|(_, p)| std::slice::from_ref(p));
                    authorize_scope(&caller, &u, roster.unwrap_or_default(), level, id)?;
                    let mut calendar = calendar_for(tx, &u, level, id, &month, person).await?;
                    if level != Level::Person {
                        count_working(tx, &u, &caller, &mut calendar).await?;
                    }
                    Ok(calendar)
                })
            },
        )
        .await
    }

    pub async fn own_schedule(
        &self,
        org: Uuid,
        user: Uuid,
        month: String,
    ) -> Result<ScheduleCalendar, ScheduleStoreError> {
        with_org_conn::<_, _, ScheduleStoreError>(&self.pool, OrgId::from_uuid(org), move |tx| {
            Box::pin(async move {
                let (first, last) = month_range(&month)?;
                let employee: Option<Uuid> =
                    sqlx::query_scalar("SELECT employee_id FROM users WHERE id = $1")
                        .bind(user)
                        .fetch_optional(tx.as_mut())
                        .await?
                        .flatten();
                let employee = employee.ok_or(ScheduleStoreError::Forbidden)?;
                let org = load_org(tx).await?;
                let u = Universe::load(tx, org, (first.year(), first.year())).await?;
                let me = person_near(tx, employee, today_kst().clamp(first, last))
                    .await?
                    .ok_or(ScheduleStoreError::NotFound(codes::SCOPE_NOT_FOUND))?;
                calendar_for(tx, &u, Level::Person, employee, &month, Some(me)).await
            })
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::month_range;
    use time::macros::date;

    #[test]
    fn a_month_spans_its_first_to_last_day() {
        assert_eq!(
            month_range("2026-02").unwrap(),
            (date!(2026 - 02 - 01), date!(2026 - 02 - 28))
        );
        assert_eq!(
            month_range("2026-12").unwrap(),
            (date!(2026 - 12 - 01), date!(2026 - 12 - 31))
        );
        assert!(month_range("2026-13").is_err());
        assert!(month_range("x").is_err());
        // The last month the calendar can hold has no day after it to work back from.
        assert!(month_range("9999-12").is_err());
    }
}
