// SPDX-License-Identifier: LicenseRef-Proprietary
//! Clock events of a day that its month's close, or a payroll lock, already covered when they came.
//! They are kept like any other, and no closed record holds them until a person decides.

use std::collections::{BTreeSet, HashMap};

use console_attendance_application::overtime::LateClockRow;
use console_attendance_domain::records::{EntryKind, evaluate_with_decisions};
use console_attendance_domain::schedule::{DayKind, Window};
use console_platform_db::payroll_locks_by_day;
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};
use uuid::Uuid;

use super::clocks::{Clocks, clocks};
use super::entries::current;
use super::roster::{Member, load_members};
use super::thresholds::RecordSettings;
use crate::schedule::universe::{Universe, today_kst};
use crate::schedule::{ScheduleStoreError, org::load_org};

/// The first day anything of `$2..=$3` was closed or locked on.
const FIRST_CLOSED_SQL: &str = "SELECT LEAST( \
     (SELECT min((locked_at AT TIME ZONE 'Asia/Seoul')::date) FROM period_locks \
       WHERE org_id = $1 AND domain = 'payroll' AND period_start <= $3 AND period_end >= $2), \
     (SELECT min((closed_at AT TIME ZONE 'Asia/Seoul')::date) FROM attendance_month_closes \
       WHERE org_id = $1 AND month BETWEEN date_trunc('month', $2::date) AND $3))";

/// The days that a workplace's close covered by the day itself, and whether it still does: a
/// company-wide unlock of the month reopens it. A company-wide close has a payroll lock instead.
const WORKPLACE_CLOSED_SQL: &str = "SELECT d.employee_id, d.day, bool_or(COALESCE(( \
     SELECT period_lock_effective(l) FROM period_locks l \
     WHERE l.org_id = c.org_id AND l.domain = 'payroll' AND l.pay_group_id IS NULL \
       AND l.period_start <= c.month AND l.period_end >= (c.month + interval '1 month - 1 day')::date \
     ORDER BY l.locked_at DESC LIMIT 1), true)) \
   FROM unnest($2::uuid[], $3::date[]) d(employee_id, day) \
   JOIN attendance_month_closes c ON c.org_id = $1 AND c.month = date_trunc('month', d.day)::date \
     AND (c.closed_at AT TIME ZONE 'Asia/Seoul')::date <= d.day \
   JOIN employment_assignments a ON a.org_id = $1 AND a.employee_id = d.employee_id AND a.superseded_at IS NULL \
     AND a.valid_from <= d.day AND (a.valid_to IS NULL OR a.valid_to > d.day) \
   JOIN workplaces w ON w.org_id = $1 AND w.id = a.workplace_id AND w.default_branch_id = c.branch_id \
   GROUP BY 1, 2";

/// Those of `days` that were closed by then, and whether they still are.
async fn closed_by_then(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    days: Vec<(Uuid, Date)>,
) -> Result<HashMap<(Uuid, Date), bool>, sqlx::Error> {
    let (people, dates): (Vec<_>, Vec<_>) = days.into_iter().unzip();
    let locks = payroll_locks_by_day(tx, org, &people, &dates).await?;
    let mut closed: HashMap<_, _> = locks
        .into_iter()
        .map(|l| ((l.employee, l.day), l.in_force))
        .collect();
    let closes: Vec<(Uuid, Date, bool)> = sqlx::query_as(WORKPLACE_CLOSED_SQL)
        .bind(org)
        .bind(people)
        .bind(dates)
        .fetch_all(tx.as_mut())
        .await?;
    for (person, day, still) in closes {
        *closed.entry((person, day)).or_default() |= still;
    }
    Ok(closed)
}

/// Whether `day` is closed now to a clock event of the employee's.
pub async fn closed_to_clocks(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    day: Date,
) -> Result<bool, sqlx::Error> {
    let closed = closed_by_then(tx, org, vec![(employee, day)]).await?;
    Ok(closed.into_values().any(|still| still))
}

/// The clocked days of `people` that were closed by then, whatever is recorded for them since.
pub(super) async fn late_clocks(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    people: &[Uuid],
    first: Date,
    last: Date,
) -> Result<HashMap<Uuid, Clocks>, sqlx::Error> {
    let since: Option<Date> = sqlx::query_scalar(FIRST_CLOSED_SQL)
        .bind(org)
        .bind(first)
        .bind(last)
        .fetch_one(tx.as_mut())
        .await?;
    let Some(first) = since.map(|day| day.max(first)).filter(|day| *day <= last) else {
        return Ok(HashMap::new());
    };
    let mut clocked = clocks(tx, people, first, last).await?;
    let days = clocked
        .iter()
        .flat_map(|(person, days)| days.keys().map(|day| (*person, *day)))
        .collect();
    let closed = closed_by_then(tx, org, days).await?;
    clocked.retain(|person, days| {
        days.retain(|day, _| closed.contains_key(&(*person, *day)));
        !days.is_empty()
    });
    Ok(clocked)
}

/// Those of [`late_clocks`] on days of `members` that no record holds yet.
pub(super) async fn unrecorded(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    members: &[Member],
    first: Date,
    last: Date,
) -> Result<HashMap<Uuid, BTreeSet<Date>>, ScheduleStoreError> {
    let people: Vec<Uuid> = members.iter().map(|m| m.id).collect();
    let mut late = late_clocks(tx, org, &people, first, last).await?;
    if late.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<Uuid> = late.keys().copied().collect();
    let entries = current(tx, first, last, Some(&ids)).await?;
    let waits = |m: &Member, day: Date| {
        let entry = entries.get(&(m.id, day));
        m.on(day).is_some() && entry.is_none_or(|e| e.kind == EntryKind::Void)
    };
    Ok(members
        .iter()
        .filter_map(|m| {
            let days = late.remove(&m.id)?.into_keys();
            Some((m.id, days.filter(|day| waits(m, *day)).collect()))
        })
        .filter(|(_, days): &(_, BTreeSet<_>)| !days.is_empty())
        .collect())
}

/// [`late_clocks`] of a payroll roster before today, for payroll to ask about: whoever is at work
/// now has yet to clock out.
pub async fn payroll_late_clocks(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    people: &[Uuid],
    first: Date,
    last: Date,
) -> Result<Vec<LateClockRow>, ScheduleStoreError> {
    let last = last.min(today_kst() - Duration::days(1));
    let late = late_clocks(tx, org, people, first, last).await?;
    if late.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<Uuid> = late.keys().copied().collect();
    let model = load_org(tx).await?;
    let universe = Universe::load(tx, model, (first.year(), last.year())).await?;
    let members: HashMap<_, _> = load_members(tx, first, last, Some(&ids))
        .await?
        .into_iter()
        .map(|m| (m.id, m))
        .collect();
    let entities = members.values().flat_map(|m| m.setting_entities());
    let settings = RecordSettings::load(tx, org, entities).await?;
    let mut rows = Vec::new();
    for (person, days) in late {
        for (day, clock) in days {
            let window = clock.in_minutes.zip(clock.out_minutes);
            let window = window.filter(|(start, end)| start < end);
            let mut owed = true;
            if let Some(((start, end), placed)) =
                window.zip(members.get(&person).and_then(|m| m.on(day)))
            {
                let (_, plan) = universe.day(&placed, &universe.layers_for(&placed), day);
                if plan.kind != DayKind::NoSchedule {
                    let worked = [Window { start, end }];
                    let kind = Some(EntryKind::Times);
                    let (_, r) = evaluate_with_decisions(&plan, kind, &worked, (&[], &[], &[]));
                    let notice = settings.for_entity(placed.legal_entity_id)?.notice_minutes;
                    owed = r.outside_scheduled > notice;
                }
            }
            rows.push(LateClockRow {
                employee_id: person,
                work_date: day,
                in_minutes: clock.in_minutes,
                out_minutes: clock.out_minutes,
                owed,
            });
        }
    }
    Ok(rows)
}
