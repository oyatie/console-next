// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a month close freezes: every person's days of the month, in minutes by category,
//! evaluated as the grid evaluates them. Payroll reads these rows, never a live recompute,
//! so a decision made after the close cannot change what was paid.

use console_attendance_domain::records::{EntryKind, Mark, RECOGNITION_RULE_V2};
use console_platform_db::{PeriodLockDomain, await_period_lock_key};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use std::collections::{BTreeMap, BTreeSet};
use time::{Date, Duration};
use uuid::Uuid;

use super::close_marks::count_blocking;
use super::decisions::DayRecords;
use super::roster::load_members;
use super::thresholds::RecordSettings;
use super::weekly_limit::{FirstRuleMonths, PartTime, lead, person_days};
use crate::schedule::org::load_org;
use crate::schedule::preview::branch_of;
use crate::schedule::universe::{Universe, today_kst};
use crate::schedule::{Closes, ScheduleStoreError};

mod plan;
pub use plan::fill_planned_minutes;

/// One `attendance_month_closes` row.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CloseRef {
    pub id: Uuid,
    pub month: Date,
    pub branch: Option<Uuid>,
}

/// The stored code of an enum, as its JSON form spells it.
fn code(value: Value) -> Result<String, ScheduleStoreError> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or(ScheduleStoreError::Corrupt("attendance snapshot code"))
}

/// The day rows, column by column, for one `UNNEST` insert.
#[derive(Default)]
pub(crate) struct Columns {
    employee: Vec<Uuid>,
    date: Vec<Date>,
    day_kind: Vec<String>,
    entry_kind: Vec<Option<String>>,
    off_work: Vec<Option<String>>,
    /// The eight buckets, then scheduled, late, early, away, open and planned minutes.
    minutes: [Vec<i32>; 14],
    /// The days' blocking marks, by mark: what the close checks, from the same judgement it stores.
    pub blocking: BTreeMap<Mark, i64>,
}

fn int(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// Every person's days of the close's month under `rule`, as a snapshot of it holds them.
pub(crate) async fn evaluate(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    close: CloseRef,
    rule: &'static str,
) -> Result<Columns, ScheduleStoreError> {
    let first = close.month;
    let last = (first + Duration::days(31)).replace_day(1).unwrap_or(first) - Duration::days(1);
    // The weekly limit counts the days of a week that began in the month before.
    let lead = lead(first);
    let model = load_org(tx).await?;
    let u = Universe::load(tx, model, (lead.year(), last.year())).await?;
    let members = load_members(tx, lead, last, None).await?;
    let ids: Vec<Uuid> = members.iter().map(|m| m.id).collect();
    let settings =
        RecordSettings::load(tx, org, members.iter().flat_map(|m| m.setting_entities())).await?;
    let mut records = DayRecords::load(tx, org, lead, last, &ids).await?;
    let part_time = PartTime::load(tx, &ids, lead, last).await?;
    let today = today_kst();
    let mut out = Columns::default();
    let weekly = |d: Date| rule == RECOGNITION_RULE_V2 && d >= first;
    for m in &members {
        for (d, p, e, entry) in person_days(
            &u,
            m,
            lead,
            last,
            &mut records,
            &settings,
            today,
            &part_time,
            weekly,
        )? {
            if d < first || close.branch.is_some_and(|b| branch_of(&u, &p) != Some(b)) {
                continue;
            }
            count_blocking(&mut out.blocking, &e);
            let (pva, r) = (e.planned_vs_actual, e.recognition);
            out.employee.push(m.id);
            out.date.push(d);
            out.day_kind.push(code(json!(e.plan.kind))?);
            let kind = entry.map(|x| x.kind).filter(|k| *k != EntryKind::Void);
            out.entry_kind.push(kind.map(|k| k.as_str().to_owned()));
            out.off_work
                .push(e.off_work.map(|o| code(json!(o))).transpose()?);
            // As every close stored them: leave of half a day stays in, as payroll has read it.
            let [late, early, away] = e.missing;
            let rest = [
                pva.scheduled_minutes,
                late,
                early,
                away,
                r.excess_open,
                plan::planned(&e.plan),
            ];
            for (column, value) in out
                .minutes
                .iter_mut()
                .zip(pva.buckets.into_iter().chain(rest))
            {
                column.push(int(value));
            }
        }
    }
    Ok(out)
}

/// Stores the days evaluated for each close under its rule as its next snapshot generation.
pub(crate) async fn store(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    taken: Vec<(CloseRef, &'static str, Columns)>,
    actor: Uuid,
    backfill: bool,
) -> Result<(), ScheduleStoreError> {
    // The snapshots refer to these people. Lock them once for all closes, in the order a change
    // of many people locks them, and only now: voiding or removing one waits until the commit.
    let people: BTreeSet<Uuid> = taken
        .iter()
        .flat_map(|(_, _, days)| days.employee.iter().copied())
        .collect();
    sqlx::query("SELECT 1 FROM employees WHERE id = ANY($1) ORDER BY id FOR KEY SHARE")
        .bind(people.into_iter().collect::<Vec<_>>())
        .execute(tx.as_mut())
        .await?;
    for (close, rule, days) in taken {
        write(tx, org, close, actor, rule, backfill, &days).await?;
    }
    Ok(())
}

/// Writes the close's next snapshot generation and marks the one it replaces.
async fn write(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    close: CloseRef,
    actor: Uuid,
    rule: &'static str,
    backfill: bool,
    out: &Columns,
) -> Result<(), ScheduleStoreError> {
    supersede(tx, close.id).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO attendance_close_snapshots \
           (org_id, close_id, month, generation, rule_version, backfill, taken_by) \
         SELECT $1, $2, $3, COALESCE(max(generation), 0) + 1, $4, $5, $6 \
         FROM attendance_close_snapshots WHERE close_id = $2 \
         RETURNING id",
    )
    .bind(org)
    .bind(close.id)
    .bind(close.month)
    .bind(rule)
    .bind(backfill)
    .bind(actor)
    .fetch_one(tx.as_mut())
    .await?;
    let mut insert = sqlx::query(
        "INSERT INTO attendance_close_snapshot_days (org_id, snapshot_id, employee_id, work_date, \
           day_kind, entry_kind, off_work, plain, night, overtime, overtime_night, holiday, \
           holiday_night, holiday_overtime, holiday_overtime_night, scheduled_minutes, late_minutes, \
           early_minutes, away_minutes, excess_open_minutes, planned_minutes) \
         SELECT $1, $2, * FROM UNNEST($3::uuid[], $4::date[], $5::text[], $6::text[], $7::text[], \
           $8::int[], $9::int[], $10::int[], $11::int[], $12::int[], $13::int[], $14::int[], \
           $15::int[], $16::int[], $17::int[], $18::int[], $19::int[], $20::int[], $21::int[])",
    )
    .bind(org)
    .bind(id)
    .bind(&out.employee)
    .bind(&out.date)
    .bind(&out.day_kind)
    .bind(&out.entry_kind)
    .bind(&out.off_work);
    for column in &out.minutes {
        insert = insert.bind(column);
    }
    insert.execute(tx.as_mut()).await?;
    Ok(())
}

async fn supersede(tx: &mut Transaction<'_, Postgres>, close: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE attendance_close_snapshots SET superseded_at = now() \
         WHERE close_id = $1 AND superseded_at IS NULL",
    )
    .bind(close)
    .execute(tx.as_mut())
    .await
    .map(drop)
}

/// Brings the snapshots of every close of `first..=last`'s months up to date before payroll
/// reads them. A closed month without a current snapshot was closed before snapshots were
/// taken, or reopened and closed again since: it gets one now, under the month's rule
/// ([`FirstRuleMonths`]). A month reopened and still open keeps
/// no current snapshot, so payroll cannot read it as closed.
pub async fn ensure_close_snapshots(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    first: Date,
    last: Date,
    actor: Uuid,
) -> Result<(), ScheduleStoreError> {
    // Serialised with the closes, and with writes into these months.
    let mut month = first.replace_day(1).unwrap_or(first);
    while month <= last {
        crate::close_month_lock(tx, org, month).await?;
        month = (month + Duration::days(31)).replace_day(1).unwrap_or(month);
    }
    take_stale(tx, org, (first, last), actor).await
}

/// What the close of `first..=last`'s months would change in the snapshots, worked out
/// without writing: the months it would snapshot, the current snapshots it would replace or
/// retire, and the person-days its new snapshots would hold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClosePreview {
    pub months: Vec<Date>,
    pub retired: Vec<Uuid>,
    pub employees: Vec<Uuid>,
    pub dates: Vec<Date>,
}

/// The snapshots a close would take, read only: no month lock, no snapshot written, so a read
/// neither waits on a close or an attendance write nor makes one wait.
pub async fn preview_close_snapshots(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    first: Date,
    last: Date,
) -> Result<ClosePreview, ScheduleStoreError> {
    let mut preview = ClosePreview::default();
    for (close, rule) in stale(tx, first, last).await? {
        preview.retired.extend(
            sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM attendance_close_snapshots WHERE close_id = $1 AND superseded_at IS NULL",
            )
            .bind(close.id)
            .fetch_all(tx.as_mut())
            .await?,
        );
        if let Some(rule) = rule {
            let days = evaluate(tx, org, close, rule).await?;
            preview.employees.extend(days.employee);
            preview.dates.extend(days.date);
            preview.months.push(close.month);
        }
    }
    preview.months.dedup();
    Ok(preview)
}

/// Takes each stale close's next snapshot, or retires the snapshot of a reopened month.
async fn take_stale(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    (first, last): (Date, Date),
    actor: Uuid,
) -> Result<(), ScheduleStoreError> {
    let mut closed = Vec::new();
    for (close, rule) in stale(tx, first, last).await? {
        match rule {
            Some(rule) => closed.push((close, rule)),
            None => supersede(tx, close.id).await?,
        }
    }
    if closed.is_empty() {
        return Ok(());
    }
    // A schedule or HR change takes only the key. One that found a month open just before its
    // window ended may still be in progress; one that gets the key from here on is refused.
    await_period_lock_key(tx, PeriodLockDomain::Payroll, org).await?;
    let mut taken = Vec::with_capacity(closed.len());
    for (close, rule) in closed {
        taken.push((close, rule, evaluate(tx, org, close, rule).await?));
    }
    store(tx, org, taken, actor, true).await
}

/// Each close of `first..=last`'s months whose snapshot is not current: with the rule to take
/// it under, or `None` when the month is reopened and its snapshot is only to be retired.
async fn stale(
    tx: &mut Transaction<'_, Postgres>,
    first: Date,
    last: Date,
) -> Result<Vec<(CloseRef, Option<&'static str>)>, ScheduleStoreError> {
    let mut stale = Vec::new();
    let closes: Vec<(Uuid, Date, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, month, branch_id FROM attendance_month_closes \
         WHERE month BETWEEN date_trunc('month', $1::date)::date AND $2 \
         ORDER BY month, branch_id NULLS FIRST",
    )
    .bind(first)
    .bind(last)
    .fetch_all(tx.as_mut())
    .await?;
    if closes.is_empty() {
        return Ok(stale);
    }
    let states = Closes::load(tx).await?;
    // Read before any backfill below gives a close its first snapshot.
    let rules = FirstRuleMonths::load(tx).await?;
    for (id, month, branch) in closes {
        if states.state(month, &[branch]).takes_writes() {
            stale.push((CloseRef { id, month, branch }, None));
            continue;
        }
        // Current, and taken after the month was last reopened.
        let current: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM attendance_close_snapshots s \
               WHERE s.close_id = $1 AND s.superseded_at IS NULL \
                 AND NOT EXISTS (SELECT 1 FROM period_locks l \
                   WHERE l.domain = 'payroll' AND l.pay_group_id IS NULL \
                     AND l.period_start <= (s.month + interval '1 month' - interval '1 day')::date \
                     AND l.period_end >= s.month AND l.unlocked_at > s.taken_at))",
        )
        .bind(id)
        .fetch_one(tx.as_mut())
        .await?;
        if current {
            continue;
        }
        stale.push((CloseRef { id, month, branch }, Some(rules.rule(month))));
    }
    Ok(stale)
}
