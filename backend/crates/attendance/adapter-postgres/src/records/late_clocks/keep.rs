// SPDX-License-Identifier: LicenseRef-Proprietary
//! HR keeps the record of a day as it is beside what the person clocked after the close, or takes
//! that back. No hours and no record change, so a closed month takes the decision.

use std::collections::{BTreeMap, HashMap, HashSet};

use console_attendance_application::CallerScope;
use console_attendance_application::records::{KeepDay, KeepInput, MAX_CELLS};
use console_attendance_application::records_read::KeptRecord;
use console_kernel_core::{AuditEvent, OrgId};
use console_platform_db::with_audits;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::{LateDay, late_days, load};
use crate::PgAttendanceStore;
use crate::records::own_record::{recorded_alone, records_alone};
use crate::records::roster::own_employee;
use crate::records::thresholds::RecordSettings;
use crate::schedule::preview::visible;
use crate::schedule::{ScheduleStoreError, audit, codes};

/// The decision in force of each entry whose record HR keeps.
pub(super) async fn kept_records(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    entries: &[Uuid],
) -> Result<HashMap<Uuid, KeptRecord>, sqlx::Error> {
    if entries.is_empty() {
        return Ok(HashMap::new());
    }
    type Row = (
        Uuid,
        bool,
        String,
        OffsetDateTime,
        OffsetDateTime,
        Option<i32>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT DISTINCT ON (k.entry_id) k.entry_id, k.keep, COALESCE(u.display_name, ''), k.decided_at, k.clocked_at, k.left_out_minutes \
         FROM attendance_kept_records k \
         LEFT JOIN person_accounts_current u ON u.org_id = k.org_id AND u.id = k.decided_by \
         WHERE k.org_id = $1 AND k.entry_id = ANY($2) \
         ORDER BY k.entry_id, k.decided_at DESC, k.id",
    )
    .bind(org)
    .bind(entries)
    .fetch_all(tx.as_mut())
    .await?;
    let kept = rows.into_iter().filter(|row| row.1);
    let kept = kept.map(|(entry, _, by_name, at, clocked_at, left_out)| {
        let left_out_minutes = left_out.and_then(|m| u32::try_from(m).ok());
        let decision = KeptRecord {
            by_name,
            at,
            clocked_at,
            left_out_minutes,
            time_missing: false,
        };
        (entry, decision)
    });
    Ok(kept.collect())
}

/// Whose day each of these records is of.
async fn person_days(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    entries: &[Uuid],
) -> Result<Vec<(Uuid, Uuid, Date)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, employee_id, work_date FROM attendance_entries WHERE org_id = $1 AND id = ANY($2)",
    )
    .bind(org)
    .bind(entries)
    .fetch_all(tx.as_mut())
    .await
}

/// The days of these records that a close left out, by record.
async fn left_out_days(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    days: &[KeepDay],
) -> Result<HashMap<Uuid, LateDay>, ScheduleStoreError> {
    let entries: HashSet<Uuid> = days.iter().map(|d| d.entry_id).collect();
    let entries: Vec<Uuid> = entries.into_iter().collect();
    let found = person_days(tx, caller.org_id, &entries).await?;
    let dates = || found.iter().map(|x| x.2);
    let range = dates().min().zip(dates().max());
    let Some(range) = range.filter(|_| found.len() == entries.len()) else {
        return Err(ScheduleStoreError::NotFound(codes::ENTRY_NOT_FOUND));
    };
    let people: HashSet<Uuid> = found.iter().map(|x| x.1).collect();
    let people: Vec<Uuid> = people.into_iter().collect();
    let (members, u) = load(tx, &people, range).await?;
    for (_, person, date) in &found {
        let member = members.iter().find(|m| m.id == *person);
        let placed = member.and_then(|m| m.on(*date));
        if !placed.is_some_and(|p| visible(caller, &u, &p)) {
            return Err(ScheduleStoreError::Forbidden);
        }
    }
    if let Some(own) = own_employee(tx, caller.user_id).await? {
        let mine = members.iter().find(|m| m.id == own);
        let dates = found.iter().filter(|x| x.1 == own).map(|x| x.2);
        let dates: Vec<_> = dates.collect();
        if !dates.is_empty() && !records_alone(tx, caller, mine, &dates).await? {
            return Err(ScheduleStoreError::Invalid(codes::OWN_ROW));
        }
    }
    let members: Vec<_> = members.iter().collect();
    let mut settings = RecordSettings::default();
    let late = late_days(tx, caller.org_id, &u, &members, range, &mut settings).await?;
    let days = late.into_values().flat_map(BTreeMap::into_values);
    let days = days.filter_map(|day| Some((day.clock_difference.entry_id?, day)));
    Ok(days.collect())
}

/// What the decision about each day leaves out of its record.
async fn decided(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    input: &KeepInput,
) -> Result<Vec<(KeepDay, Option<i32>)>, ScheduleStoreError> {
    let late = left_out_days(tx, caller, &input.days).await?;
    let mut out = Vec::new();
    for day in input.days.iter().copied().collect::<HashSet<_>>() {
        // The record was changed, or the person clocked again, since the caller read the day.
        let now = late.get(&day.entry_id);
        let now = now.filter(|now| now.clock_difference.clocked_at == day.clocked_at);
        let now = now.ok_or(ScheduleStoreError::Conflict(codes::LATE_CLOCK_CHANGED))?;
        if now.kept.is_some() != input.keep {
            out.push((day, minutes_left_out(now)));
        }
    }
    Ok(out)
}

fn minutes_left_out(day: &LateDay) -> Option<i32> {
    let minutes = day.clock_difference.left_out_minutes?;
    i32::try_from(minutes).ok()
}

/// Keeps the records just written on days whose clock events were on screen: the save was the
/// decision. One that the person has clocked past since waits for the next.
pub(in crate::records) async fn keep_written(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    written: Vec<KeepDay>,
) -> Result<Vec<AuditEvent>, ScheduleStoreError> {
    if written.is_empty() {
        return Ok(Vec::new());
    }
    let late = left_out_days(tx, caller, &written).await?;
    let days = written.into_iter().filter_map(|day| {
        let now = late.get(&day.entry_id)?;
        let seen = now.clock_difference.clocked_at == day.clocked_at;
        seen.then(|| (day, minutes_left_out(now)))
    });
    store(tx, caller, true, &days.collect::<Vec<_>>()).await
}

async fn store(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    keep: bool,
    days: &[(KeepDay, Option<i32>)],
) -> Result<Vec<AuditEvent>, ScheduleStoreError> {
    sqlx::query(
        "INSERT INTO attendance_kept_records (org_id, entry_id, clocked_at, left_out_minutes, keep, decided_by) \
         SELECT $1, d.entry_id, d.clocked_at, d.left_out, $5, $6 \
         FROM unnest($2::uuid[], $3::timestamptz[], $4::int[]) d(entry_id, clocked_at, left_out)",
    )
    .bind(caller.org_id)
    .bind(days.iter().map(|d| d.0.entry_id).collect::<Vec<_>>())
    .bind(days.iter().map(|d| d.0.clocked_at).collect::<Vec<_>>())
    .bind(days.iter().map(|d| d.1).collect::<Vec<_>>())
    .bind(keep)
    .bind(caller.user_id)
    .execute(tx.as_mut())
    .await?;
    events(caller, keep, days)
}

fn events(
    caller: &CallerScope,
    keep: bool,
    days: &[(KeepDay, Option<i32>)],
) -> Result<Vec<AuditEvent>, ScheduleStoreError> {
    let action = if keep {
        "attendance.record.keep"
    } else {
        "attendance.record.keep_undo"
    };
    let event = |(day, left_out): &(KeepDay, Option<i32>)| {
        let after =
            json!({"clocked_at": day.clocked_at.unix_timestamp(), "left_out_minutes": left_out});
        audit(caller, action, "attendance_entry", day.entry_id, after)
    };
    days.iter().map(event).collect()
}

impl PgAttendanceStore {
    /// Returns how many days it decided: those already as asked are left alone, so a repeated
    /// request decides nothing twice.
    pub async fn keep_records(
        &self,
        caller: &CallerScope,
        input: KeepInput,
    ) -> Result<usize, ScheduleStoreError> {
        match input.days.len() {
            0 => return Err(ScheduleStoreError::Invalid(codes::NOTHING_TO_SAVE)),
            n if n > MAX_CELLS => return Err(ScheduleStoreError::Invalid(codes::BATCH_TOO_LARGE)),
            _ => {}
        }
        let caller = caller.clone();
        with_audits::<_, _, ScheduleStoreError>(
            &self.pool,
            OrgId::from_uuid(caller.org_id),
            move |tx| {
                Box::pin(async move {
                    let days = decided(tx, &caller, &input).await?;
                    let mut events = store(tx, &caller, input.keep, &days).await?;
                    let entries: Vec<Uuid> = days.iter().map(|d| d.0.entry_id).collect();
                    let whose = person_days(tx, caller.org_id, &entries).await?;
                    let whose: Vec<_> = whose.into_iter().map(|x| (x.1, x.2)).collect();
                    events.extend(recorded_alone(tx, &caller, None, &whose).await?);
                    Ok((days.len(), events))
                })
            },
        )
        .await
    }
}
