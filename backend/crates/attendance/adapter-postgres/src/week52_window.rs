// SPDX-License-Identifier: LicenseRef-Proprietary
//! Bounded time-window reader for weekly 52-hour clock pairing.
//!
//! Fetches only clock events inside `[week_start - 48h, week_end + 48h]` plus,
//! per employee, at most one immediately preceding `CLOCK_IN` (if a shift
//! opened before the buffer start) and at most one immediately following
//! `CLOCK_OUT` (if a shift closed after the buffer end). This bounds the scan
//! via `(org_id, employee_id, occurred_at DESC, id DESC)` while preserving
//! exact parity with full-timeline pairing for shifts crossing any boundary.

use console_attendance_domain::StrictDurationEvent;
use console_kernel_core::OrgId;
use sqlx::{Postgres, Row, Transaction};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{AttendanceStoreError, strict_duration_event_kind};

pub(crate) const WEEK52_BUFFER_HOURS: i64 = 48;

pub(crate) fn bounded_window(
    week_start_at: OffsetDateTime,
    week_end_at: OffsetDateTime,
) -> (OffsetDateTime, OffsetDateTime) {
    let buffer = Duration::hours(WEEK52_BUFFER_HOURS);
    (week_start_at - buffer, week_end_at + buffer)
}

pub(crate) async fn load_week52_events(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    employee_ids: &[Uuid],
    week_start_at: OffsetDateTime,
    week_end_at: OffsetDateTime,
) -> Result<Vec<StrictDurationEvent>, AttendanceStoreError> {
    if employee_ids.is_empty() {
        return Ok(Vec::new());
    }
    let (window_lo, window_hi) = bounded_window(week_start_at, week_end_at);
    let org_id = *org.as_uuid();
    let rows = sqlx::query(
        "WITH target_employees AS ( \
             SELECT unnest($1::uuid[]) AS employee_id \
         ) \
         SELECT r.id, r.employee_id, r.kind, r.occurred_at \
         FROM target_employees t \
         JOIN employee_attendance_records r \
           ON r.org_id = $4 \
          AND r.employee_id = t.employee_id \
          AND r.occurred_at >= $2 \
          AND r.occurred_at <= $3 \
         UNION ALL \
         SELECT prev.id, prev.employee_id, prev.kind, prev.occurred_at \
         FROM target_employees t \
         CROSS JOIN LATERAL ( \
             SELECT r.id, r.employee_id, r.kind, r.occurred_at \
             FROM employee_attendance_records r \
             WHERE r.org_id = $4 \
               AND r.employee_id = t.employee_id \
               AND r.kind IN ('CLOCK_IN', 'CLOCK_OUT') \
               AND r.occurred_at < $2 \
             ORDER BY r.occurred_at DESC, r.id DESC \
             LIMIT 1 \
         ) prev \
         WHERE prev.kind = 'CLOCK_IN' \
         UNION ALL \
         SELECT nxt.id, nxt.employee_id, nxt.kind, nxt.occurred_at \
         FROM target_employees t \
         CROSS JOIN LATERAL ( \
             SELECT r.id, r.employee_id, r.kind, r.occurred_at \
             FROM employee_attendance_records r \
             WHERE r.org_id = $4 \
               AND r.employee_id = t.employee_id \
               AND r.kind IN ('CLOCK_IN', 'CLOCK_OUT') \
               AND r.occurred_at > $3 \
             ORDER BY r.occurred_at ASC, r.id ASC \
             LIMIT 1 \
         ) nxt \
         WHERE nxt.kind = 'CLOCK_OUT' \
         ORDER BY employee_id, occurred_at, id",
    )
    .bind(employee_ids)
    .bind(window_lo)
    .bind(window_hi)
    .bind(org_id)
    .fetch_all(tx.as_mut())
    .await?;

    rows.iter()
        .map(|row| {
            Ok(StrictDurationEvent {
                id: row.try_get("id")?,
                employee_id: row.try_get("employee_id")?,
                kind: strict_duration_event_kind(&row.try_get::<String, _>("kind")?),
                occurred_at: row.try_get("occurred_at")?,
            })
        })
        .collect()
}

/// Pure mirror of `load_week52_events` window selection for unit verification.
#[cfg(test)]
fn select_bounded_events(
    all_events: &[StrictDurationEvent],
    week_start_at: OffsetDateTime,
    week_end_at: OffsetDateTime,
) -> Vec<StrictDurationEvent> {
    use console_attendance_domain::StrictDurationEventKind;
    use std::collections::BTreeMap;

    let (window_lo, window_hi) = bounded_window(week_start_at, week_end_at);
    let mut by_employee: BTreeMap<Uuid, Vec<StrictDurationEvent>> = BTreeMap::new();
    for event in all_events {
        by_employee
            .entry(event.employee_id)
            .or_default()
            .push(*event);
    }

    let mut selected = Vec::new();
    for mut events in by_employee.into_values() {
        events.sort_by_key(|e| (e.occurred_at, e.id));
        if let Some(prev) = events
            .iter()
            .rev()
            .find(|e| {
                e.occurred_at < window_lo
                    && matches!(
                        e.kind,
                        StrictDurationEventKind::ClockIn | StrictDurationEventKind::ClockOut
                    )
            })
            .filter(|e| e.kind == StrictDurationEventKind::ClockIn)
        {
            selected.push(*prev);
        }
        selected.extend(
            events
                .iter()
                .copied()
                .filter(|e| e.occurred_at >= window_lo && e.occurred_at <= window_hi),
        );
        if let Some(nxt) = events
            .iter()
            .find(|e| {
                e.occurred_at > window_hi
                    && matches!(
                        e.kind,
                        StrictDurationEventKind::ClockIn | StrictDurationEventKind::ClockOut
                    )
            })
            .filter(|e| e.kind == StrictDurationEventKind::ClockOut)
        {
            selected.push(*nxt);
        }
    }
    selected.sort_by_key(|e| (e.employee_id, e.occurred_at, e.id));
    selected
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::week52_hours;
    use console_attendance_domain::StrictDurationEventKind;

    fn clock(
        employee_id: Uuid,
        id: u128,
        kind: StrictDurationEventKind,
        week_start: OffsetDateTime,
        offset_hours: i64,
    ) -> StrictDurationEvent {
        StrictDurationEvent {
            employee_id,
            id: Uuid::from_u128(id),
            kind,
            occurred_at: week_start + Duration::hours(offset_hours),
        }
    }

    #[test]
    fn bounded_window_matches_full_timeline_across_all_boundaries() {
        let emp = Uuid::from_u128(100);
        let week_start = OffsetDateTime::UNIX_EPOCH + Duration::days(30);
        let week_end = week_start + Duration::days(7);

        let full_timeline = vec![
            // Historical shift two weeks prior (excluded by bounded window).
            clock(emp, 1, StrictDurationEventKind::ClockIn, week_start, -300),
            clock(emp, 2, StrictDurationEventKind::ClockOut, week_start, -292),
            // Shift crossing the outer left buffer boundary (-48h): -50h -> -41h.
            clock(emp, 3, StrictDurationEventKind::ClockIn, week_start, -50),
            clock(emp, 4, StrictDurationEventKind::ClockOut, week_start, -41),
            // Overnight shift crossing week_start: -4h -> +5h (contributes 5h).
            clock(emp, 5, StrictDurationEventKind::ClockIn, week_start, -4),
            clock(emp, 6, StrictDurationEventKind::ClockOut, week_start, 5),
            // Regular mid-week shift: +24h -> +33h (contributes 9h).
            clock(emp, 7, StrictDurationEventKind::ClockIn, week_start, 24),
            clock(emp, 8, StrictDurationEventKind::ClockOut, week_start, 33),
            // Overnight shift crossing week_end (168h): 165h -> 174h (contributes 3h).
            clock(emp, 9, StrictDurationEventKind::ClockIn, week_start, 165),
            clock(emp, 10, StrictDurationEventKind::ClockOut, week_start, 174),
            // Shift crossing the outer right buffer boundary (168h + 48h = 216h): 214h -> 223h.
            clock(emp, 11, StrictDurationEventKind::ClockIn, week_start, 214),
            clock(emp, 12, StrictDurationEventKind::ClockOut, week_start, 223),
            // Future shift two weeks later (excluded by bounded window).
            clock(emp, 13, StrictDurationEventKind::ClockIn, week_start, 400),
            clock(emp, 14, StrictDurationEventKind::ClockOut, week_start, 408),
        ];

        let bounded = select_bounded_events(&full_timeline, week_start, week_end);
        assert_eq!(
            bounded.len(),
            10,
            "historical and far-future shifts are excluded"
        );

        let full_hours = week52_hours(&full_timeline, week_start, week_end).unwrap();
        let bounded_hours = week52_hours(&bounded, week_start, week_end).unwrap();
        assert_eq!(bounded_hours, full_hours);
        assert_eq!(bounded_hours.get(&emp), Some(&17.0));
    }

    #[test]
    fn bounded_window_preserves_long_shift_starting_before_buffer_into_week() {
        let emp = Uuid::from_u128(200);
        let week_start = OffsetDateTime::UNIX_EPOCH + Duration::days(30);
        let week_end = week_start + Duration::days(7);

        let full_timeline = vec![
            // Long shift opened at -60h (before -48h buffer) and closed at +6h inside the week.
            clock(emp, 1, StrictDurationEventKind::ClockIn, week_start, -60),
            clock(emp, 2, StrictDurationEventKind::ClockOut, week_start, 6),
        ];

        let bounded = select_bounded_events(&full_timeline, week_start, week_end);
        let full_hours = week52_hours(&full_timeline, week_start, week_end).unwrap();
        let bounded_hours = week52_hours(&bounded, week_start, week_end).unwrap();
        assert_eq!(bounded_hours, full_hours);
        assert_eq!(bounded_hours.get(&emp), Some(&6.0));
    }

    #[test]
    fn bounded_window_still_fails_closed_on_open_or_unmatched_events_in_week() {
        let emp = Uuid::from_u128(300);
        let week_start = OffsetDateTime::UNIX_EPOCH + Duration::days(30);
        let week_end = week_start + Duration::days(7);

        let open_in_week = vec![
            clock(emp, 1, StrictDurationEventKind::ClockIn, week_start, -50),
            clock(emp, 2, StrictDurationEventKind::ClockOut, week_start, -41),
            clock(emp, 3, StrictDurationEventKind::ClockIn, week_start, 12),
        ];
        let bounded_open = select_bounded_events(&open_in_week, week_start, week_end);
        assert!(week52_hours(&bounded_open, week_start, week_end).is_err());

        let unmatched_out = vec![
            clock(emp, 1, StrictDurationEventKind::ClockIn, week_start, -100),
            clock(emp, 2, StrictDurationEventKind::ClockOut, week_start, -92),
            clock(emp, 3, StrictDurationEventKind::ClockOut, week_start, 10),
        ];
        let bounded_unmatched = select_bounded_events(&unmatched_out, week_start, week_end);
        assert!(week52_hours(&bounded_unmatched, week_start, week_end).is_err());
    }
}
