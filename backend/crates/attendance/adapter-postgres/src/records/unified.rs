// SPDX-License-Identifier: LicenseRef-Proprietary
//! Bridges self-service punches (`employee_attendance_records`) into unified
//! `EntryRead` records using exact KST integer minutes (`0..=2880`), while
//! preserving `attendance_entries` (manual/imported HR records) as authoritative
//! when both exist for the same person-day.

use std::collections::HashMap;

use console_attendance_application::records_read::EntryRead;
use console_attendance_domain::records::EntryKind;
use console_attendance_domain::schedule::Window;
use sqlx::{Postgres, Row, Transaction};
use time::{Date, OffsetDateTime, UtcOffset};
use uuid::Uuid;

use crate::schedule::ScheduleStoreError;

pub const SELF_SERVICE_SOURCE: &str = "SELF_SERVICE";
pub const SELF_SERVICE_EVIDENCE: &str = "SELF_SERVICE_PUNCH";

#[derive(Debug, Clone)]
pub(crate) struct RawSelfPunch {
    pub id: Uuid,
    pub work_date: Date,
    pub kind: String,
    pub occurred_at: OffsetDateTime,
    pub note: Option<String>,
    pub actor_name: String,
}

/// Converts a UTC timestamp into integer KST minutes relative to `work_date`
/// midnight (`0..=2880`, supporting next-day overnight clock-outs).
pub(crate) fn kst_minute_of_work_date(work_date: Date, occurred_at: OffsetDateTime) -> Option<u16> {
    let kst = UtcOffset::from_hms(9, 0, 0).ok()?;
    let local = occurred_at.to_offset(kst);
    let day_diff = (local.date() - work_date).whole_days();
    if !(0..=1).contains(&day_diff) {
        return None;
    }
    let minutes = day_diff * 1440 + i64::from(local.hour()) * 60 + i64::from(local.minute());
    u16::try_from(minutes).ok().filter(|&m| m <= 2880)
}

/// Pairs chronological self-service events for one person-day into an
/// `EntryRead` (`TIMES` when closed spans exist, `CLOCK_IN_ONLY` when open).
pub(crate) fn synthesize_entry(events: &[RawSelfPunch]) -> Option<EntryRead> {
    let first = events.first()?;
    let last = events.last()?;
    let mut segments: Vec<Window> = Vec::new();
    let mut open_in: Option<u16> = None;

    for ev in events {
        let Some(min) = kst_minute_of_work_date(ev.work_date, ev.occurred_at) else {
            continue;
        };
        match ev.kind.as_str() {
            "CLOCK_IN" | "RETURNED" => {
                if open_in.is_none() {
                    open_in = Some(min);
                }
            }
            "CLOCK_OUT" | "OUT_FOR_WORK" => {
                if let Some(start) = open_in.take()
                    && min > start
                {
                    segments.push(Window { start, end: min });
                }
            }
            _ => {}
        }
    }

    let (kind, final_segments) = if !segments.is_empty() {
        (EntryKind::Times, segments)
    } else if let Some(start) = open_in {
        (
            EntryKind::ClockInOnly,
            vec![Window {
                start,
                end: start.saturating_add(1).min(2880),
            }],
        )
    } else if events.iter().any(|e| e.kind == "BUSINESS_TRIP") {
        (EntryKind::BusinessTrip, Vec::new())
    } else if events.iter().any(|e| e.kind == "OUT_FOR_WORK") {
        (EntryKind::OutsideWork, Vec::new())
    } else {
        return None;
    };

    Some(EntryRead {
        id: last.id,
        batch_id: first.id,
        kind,
        segments: final_segments,
        source: SELF_SERVICE_SOURCE.to_owned(),
        evidence_kind: SELF_SERVICE_EVIDENCE.to_owned(),
        reason: last.note.clone(),
        supersedes_id: None,
        undone: false,
        created_at: last.occurred_at,
        created_by_name: last.actor_name.clone(),
    })
}

/// Loads self-service punches in `[first, last]` for `people` and synthesizes
/// one `EntryRead` per `(employee_id, work_date)`.
pub(crate) async fn load_self_service_entries(
    tx: &mut Transaction<'_, Postgres>,
    first: Date,
    last: Date,
    people: &[Uuid],
) -> Result<HashMap<(Uuid, Date), EntryRead>, ScheduleStoreError> {
    if people.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(
        r#"
        SELECT r.id, r.employee_id, r.work_date, r.kind, r.occurred_at, r.note,
               COALESCE(u.display_name, '') AS actor_name
        FROM employee_attendance_records r
        LEFT JOIN person_accounts_current u
          ON u.id = r.actor_user_id AND u.org_id = r.org_id
        WHERE r.work_date BETWEEN $1 AND $2
          AND r.employee_id = ANY($3)
        ORDER BY r.employee_id, r.work_date, r.occurred_at ASC, r.id ASC
        "#,
    )
    .bind(first)
    .bind(last)
    .bind(people)
    .fetch_all(tx.as_mut())
    .await?;

    let mut grouped: HashMap<(Uuid, Date), Vec<RawSelfPunch>> = HashMap::new();
    for row in &rows {
        let employee_id: Uuid = row.try_get("employee_id")?;
        let work_date: Date = row.try_get("work_date")?;
        grouped
            .entry((employee_id, work_date))
            .or_default()
            .push(RawSelfPunch {
                id: row.try_get("id")?,
                work_date,
                kind: row.try_get("kind")?,
                occurred_at: row.try_get("occurred_at")?,
                note: row.try_get("note")?,
                actor_name: row.try_get("actor_name")?,
            });
    }

    let mut out = HashMap::with_capacity(grouped.len());
    for (key, events) in grouped {
        if let Some(entry) = synthesize_entry(&events) {
            out.insert(key, entry);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::{date, datetime};

    #[test]
    fn pairs_kst_clock_in_and_overnight_clock_out_in_exact_minutes() {
        let day = date!(2026 - 10 - 15);
        let events = vec![
            RawSelfPunch {
                id: Uuid::nil(),
                work_date: day,
                kind: "CLOCK_IN".into(),
                occurred_at: datetime!(2026-10-15 22:00:00 +09:00),
                note: None,
                actor_name: "Kim".into(),
            },
            RawSelfPunch {
                id: Uuid::nil(),
                work_date: day,
                kind: "CLOCK_OUT".into(),
                occurred_at: datetime!(2026-10-16 02:30:00 +09:00),
                note: None,
                actor_name: "Kim".into(),
            },
        ];
        let entry = synthesize_entry(&events).expect("synthesized");
        assert_eq!(entry.kind, EntryKind::Times);
        assert_eq!(entry.source, SELF_SERVICE_SOURCE);
        assert_eq!(entry.evidence_kind, SELF_SERVICE_EVIDENCE);
        assert_eq!(
            entry.segments,
            vec![Window {
                start: 1320,
                end: 1590
            }]
        );
    }

    #[test]
    fn unpaired_clock_in_yields_clock_in_only() {
        let day = date!(2026 - 10 - 15);
        let events = vec![RawSelfPunch {
            id: Uuid::nil(),
            work_date: day,
            kind: "CLOCK_IN".into(),
            occurred_at: datetime!(2026-10-15 08:55:00 +09:00),
            note: None,
            actor_name: "Lee".into(),
        }];
        let entry = synthesize_entry(&events).expect("clock in only");
        assert_eq!(entry.kind, EntryKind::ClockInOnly);
        assert_eq!(entry.segments[0].start, 535);
    }
}
