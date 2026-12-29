// SPDX-License-Identifier: LicenseRef-Proprietary
//! Clock-ins and clock-outs by the work date they belong to.

use std::collections::{BTreeMap, HashMap};

use console_attendance_application::own_month::OwnClock;
use console_attendance_application::records_read::{EntryRead, GridCell};
use console_attendance_domain::records::EntryKind;
use sqlx::{Postgres, Transaction};
use time::{Date, Duration, OffsetDateTime, UtcOffset};
use uuid::Uuid;

pub(super) type Clocks = BTreeMap<Date, OwnClock>;
pub(super) type StoredClocks = BTreeMap<Date, StoredClock>;

pub(super) struct StoredClock {
    pub clock: OwnClock,
    /// Each clock-in to its clock-out.
    pub stretches: Vec<(u16, u16)>,
    /// When the last event of the date was stored.
    pub stored_at: OffsetDateTime,
}

/// The date and the minute of it in Korea.
pub(super) fn kst(at: OffsetDateTime) -> (Date, i64) {
    let at = at.to_offset(UtcOffset::UTC) + Duration::hours(9);
    (
        at.date(),
        i64::from(at.hour()) * 60 + i64::from(at.minute()),
    )
}

/// The clock of a day whose `entry` holds nothing of it: there is none, or it is void.
pub(super) fn unrecorded(clock: Option<OwnClock>, entry: Option<&EntryRead>) -> Option<OwnClock> {
    clock.filter(|_| entry.is_none_or(|e| e.kind == EntryKind::Void))
}

/// The past days off that somebody worked by the clock alone: they need a decision, as they do
/// once recorded.
pub(super) fn only_clocked(cells: &[GridCell], today: Date) -> i64 {
    let open = |c: &&GridCell| {
        c.clocked && c.clock_difference.is_none() && c.marks.is_empty() && c.date < today
    };
    i64::try_from(cells.iter().filter(open).count()).unwrap_or(i64::MAX)
}

/// Each person's first clock-in and last clock-out of each date. What follows a clock-in belongs
/// to its date until the clock-out, so a night's clock-out does not start a day of its own.
pub(super) async fn clocks(
    tx: &mut Transaction<'_, Postgres>,
    people: &[Uuid],
    from: Date,
    to: Date,
) -> Result<HashMap<Uuid, Clocks>, sqlx::Error> {
    let stored = stored_clocks(tx, people, from, to).await?;
    let clocks = |days: StoredClocks| days.into_iter().map(|(day, stored)| (day, stored.clock));
    let people = stored.into_iter();
    Ok(people
        .map(|(id, days)| (id, clocks(days).collect()))
        .collect())
}

pub(super) async fn stored_clocks(
    tx: &mut Transaction<'_, Postgres>,
    people: &[Uuid],
    from: Date,
    to: Date,
) -> Result<HashMap<Uuid, StoredClocks>, sqlx::Error> {
    let day = Duration::days(1);
    let events: Vec<(Uuid, String, OffsetDateTime, Date, OffsetDateTime)> = sqlx::query_as(
        "SELECT employee_id, kind, occurred_at, work_date, created_at FROM employee_attendance_records \
         WHERE employee_id = ANY($1) AND work_date BETWEEN $2 AND $3 \
         ORDER BY employee_id, occurred_at, id",
    )
    .bind(people)
    .bind(from - day)
    .bind(to + day)
    .fetch_all(tx.as_mut())
    .await?;
    let mut people = HashMap::<Uuid, StoredClocks>::new();
    let mut open: Option<(Uuid, Date, Option<u16>)> = None;
    for (person, kind, at, work_date, stored_at) in events {
        // An open clock-in older than the day before was never clocked out.
        let since = open.filter(|(who, date, _)| {
            *who == person && kind != "CLOCK_IN" && work_date - *date <= day
        });
        let date = since.map_or(work_date, |(_, date, _)| date);
        let (on, minute) = kst(at);
        let minutes = u16::try_from((on - date).whole_minutes() + minute).ok();
        let clocks = people.entry(person).or_default();
        let stored = clocks.entry(date).or_insert_with(|| StoredClock {
            clock: OwnClock::default(),
            stretches: Vec::new(),
            stored_at,
        });
        stored.stored_at = stored_at.max(stored.stored_at);
        let clock = &mut stored.clock;
        match kind.as_str() {
            "CLOCK_IN" => {
                // In twice: the stretch began with the first.
                let first = open.filter(|(who, on, _)| *who == person && *on == date);
                let began = first.map_or(minutes, |(.., first)| first);
                clock.in_minutes = clock.in_minutes.or(minutes);
                clock.again_minutes = began.filter(|at| Some(*at) != clock.in_minutes);
                clock.out_minutes = None;
                open = Some((person, date, began));
            }
            "CLOCK_OUT" => {
                if let (Some((.., Some(first))), Some(last)) = (since, minutes) {
                    clock.clocked_minutes += u32::from(last.saturating_sub(first));
                    stored.stretches.push((first, last));
                }
                clock.out_minutes = minutes;
                clock.again_minutes = None;
                open = None;
            }
            _ => {}
        }
    }
    for clocks in people.values_mut() {
        clocks.retain(|date, _| (from..=to).contains(date));
    }
    Ok(people)
}
