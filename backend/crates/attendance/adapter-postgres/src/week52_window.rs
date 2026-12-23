// SPDX-License-Identifier: LicenseRef-Proprietary
//! Bounded time-window reader for weekly 52-hour clock pairing.
//!
//! Fetches all clock events inside `[week_start - 48h, week_end + 48h]` plus a
//! strictly bounded summary of each employee's prefix (`< window_lo`) and
//! suffix (`> window_hi`):
//! - Prefix emits at most 2 rows: the earliest malformed prefix witness if one
//!   exists (leading `CLOCK_OUT`, or the first adjacent same-kind pair), or
//!   otherwise the trailing open `CLOCK_IN` carrying into the window.
//! - Suffix emits at most 3 rows (at most 2 on valid timelines): the earliest
//!   malformed suffix witness (plus the first suffix row when its kind differs
//!   from the repeated kind, preserving exact failure classification across
//!   both open and closed entry states), or otherwise the minimal alternating
//!   endpoints (`first`, and `last` when `last.kind != first.kind`).
//!
//! This preserves exact mathematical parity with full-timeline
//! `strict_pair_seconds` while bounding rows transferred per employee.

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
             SELECT DISTINCT unnest($1::uuid[]) AS employee_id \
         ), \
         middle_events AS ( \
             SELECT r.id, r.employee_id, r.kind, r.occurred_at \
             FROM target_employees t \
             JOIN employee_attendance_records r \
               ON r.org_id = $4 \
              AND r.employee_id = t.employee_id \
              AND r.kind IN ('CLOCK_IN', 'CLOCK_OUT') \
              AND r.occurred_at >= $2 \
              AND r.occurred_at <= $3 \
         ), \
         prefix_numbered AS ( \
             SELECT r.id, r.employee_id, r.kind, r.occurred_at, \
                    ROW_NUMBER() OVER ( \
                        PARTITION BY r.employee_id ORDER BY r.occurred_at ASC, r.id ASC \
                    ) AS rn, \
                    COUNT(*) OVER (PARTITION BY r.employee_id) AS total, \
                    LAG(r.kind) OVER ( \
                        PARTITION BY r.employee_id ORDER BY r.occurred_at ASC, r.id ASC \
                    ) AS prev_kind \
             FROM target_employees t \
             JOIN employee_attendance_records r \
               ON r.org_id = $4 \
              AND r.employee_id = t.employee_id \
              AND r.kind IN ('CLOCK_IN', 'CLOCK_OUT') \
              AND r.occurred_at < $2 \
         ), \
         prefix_annotated AS ( \
             SELECT p.id, p.employee_id, p.kind, p.occurred_at, p.rn, p.total, \
                    MIN(CASE \
                        WHEN (p.rn = 1 AND p.kind = 'CLOCK_OUT') OR p.kind = p.prev_kind \
                        THEN p.rn \
                    END) OVER (PARTITION BY p.employee_id) AS first_anom_rn \
             FROM prefix_numbered p \
         ), \
         prefix_events AS ( \
             SELECT p.id, p.employee_id, p.kind, p.occurred_at \
             FROM prefix_annotated p \
             WHERE (p.first_anom_rn IS NOT NULL \
                    AND (p.rn = p.first_anom_rn \
                         OR (p.first_anom_rn > 1 AND p.rn = p.first_anom_rn - 1))) \
                OR (p.first_anom_rn IS NULL AND p.rn = p.total AND p.kind = 'CLOCK_IN') \
         ), \
         suffix_numbered AS ( \
             SELECT r.id, r.employee_id, r.kind, r.occurred_at, \
                    ROW_NUMBER() OVER ( \
                        PARTITION BY r.employee_id ORDER BY r.occurred_at ASC, r.id ASC \
                    ) AS rn, \
                    COUNT(*) OVER (PARTITION BY r.employee_id) AS total, \
                    LAG(r.kind) OVER ( \
                        PARTITION BY r.employee_id ORDER BY r.occurred_at ASC, r.id ASC \
                    ) AS prev_kind, \
                    FIRST_VALUE(r.kind) OVER ( \
                        PARTITION BY r.employee_id ORDER BY r.occurred_at ASC, r.id ASC \
                    ) AS first_kind \
             FROM target_employees t \
             JOIN employee_attendance_records r \
               ON r.org_id = $4 \
              AND r.employee_id = t.employee_id \
              AND r.kind IN ('CLOCK_IN', 'CLOCK_OUT') \
              AND r.occurred_at > $3 \
         ), \
         suffix_annotated AS ( \
             SELECT s.id, s.employee_id, s.kind, s.occurred_at, s.rn, s.total, s.first_kind, \
                    MIN(CASE WHEN s.kind = s.prev_kind THEN s.rn END) \
                        OVER (PARTITION BY s.employee_id) AS first_anom_rn \
             FROM suffix_numbered s \
         ), \
         suffix_resolved AS ( \
             SELECT s.id, s.employee_id, s.kind, s.occurred_at, s.rn, s.total, \
                    s.first_kind, s.first_anom_rn, \
                    MAX(CASE WHEN s.rn = s.first_anom_rn THEN s.kind END) \
                        OVER (PARTITION BY s.employee_id) AS first_anom_kind \
             FROM suffix_annotated s \
         ), \
         suffix_events AS ( \
             SELECT s.id, s.employee_id, s.kind, s.occurred_at \
             FROM suffix_resolved s \
             WHERE (s.first_anom_rn IS NOT NULL \
                    AND (s.rn = s.first_anom_rn - 1 \
                         OR s.rn = s.first_anom_rn \
                         OR (s.rn = 1 AND s.first_kind <> s.first_anom_kind))) \
                OR (s.first_anom_rn IS NULL \
                    AND (s.rn = 1 OR (s.rn = s.total AND s.kind <> s.first_kind))) \
         ) \
         SELECT id, employee_id, kind, occurred_at FROM prefix_events \
         UNION ALL \
         SELECT id, employee_id, kind, occurred_at FROM middle_events \
         UNION ALL \
         SELECT id, employee_id, kind, occurred_at FROM suffix_events \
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
        if matches!(
            event.kind,
            StrictDurationEventKind::ClockIn | StrictDurationEventKind::ClockOut
        ) {
            by_employee
                .entry(event.employee_id)
                .or_default()
                .push(*event);
        }
    }

    let mut selected = Vec::new();
    for mut events in by_employee.into_values() {
        events.sort_by_key(|e| (e.occurred_at, e.id));

        let prefix: Vec<StrictDurationEvent> = events
            .iter()
            .copied()
            .filter(|e| e.occurred_at < window_lo)
            .collect();
        let first_prefix_anom = prefix.iter().enumerate().find_map(|(idx, ev)| {
            let leading_out = idx == 0 && ev.kind == StrictDurationEventKind::ClockOut;
            let repeated = idx > 0 && ev.kind == prefix[idx - 1].kind;
            (leading_out || repeated).then_some(idx)
        });
        if let Some(anom) = first_prefix_anom {
            if anom > 0 {
                selected.push(prefix[anom - 1]);
            }
            selected.push(prefix[anom]);
        } else if let Some(last) = prefix.last()
            && last.kind == StrictDurationEventKind::ClockIn
        {
            selected.push(*last);
        }

        selected.extend(
            events
                .iter()
                .copied()
                .filter(|e| e.occurred_at >= window_lo && e.occurred_at <= window_hi),
        );

        let suffix: Vec<StrictDurationEvent> = events
            .iter()
            .copied()
            .filter(|e| e.occurred_at > window_hi)
            .collect();
        if let Some(first) = suffix.first().copied() {
            let first_suffix_anom =
                (1..suffix.len()).find(|&idx| suffix[idx].kind == suffix[idx - 1].kind);
            if let Some(anom) = first_suffix_anom {
                let anom_kind = suffix[anom].kind;
                if first.kind != anom_kind {
                    selected.push(first);
                }
                selected.push(suffix[anom - 1]);
                selected.push(suffix[anom]);
            } else {
                selected.push(first);
                if let Some(last) = suffix.last().copied()
                    && last.kind != first.kind
                {
                    selected.push(last);
                }
            }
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
    use console_attendance_domain::{
        AttendanceDomainError, StrictDurationEventKind, StrictDurationWindow, strict_pair_seconds,
    };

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
        assert_eq!(bounded_hours.get(&emp), Some(&(17 * 3600)));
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
        assert_eq!(bounded_hours.get(&emp), Some(&(6 * 3600)));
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

    #[test]
    fn bounded_window_preserves_prefix_and_suffix_anomalies() {
        let emp = Uuid::from_u128(400);
        let week_start = OffsetDateTime::UNIX_EPOCH + Duration::days(30);
        let week_end = week_start + Duration::days(7);
        let window = StrictDurationWindow::new(week_start, week_end).unwrap();

        let cases = [
            (
                "repeated clock-in before buffer",
                vec![
                    clock(emp, 1, StrictDurationEventKind::ClockIn, week_start, -60),
                    clock(emp, 2, StrictDurationEventKind::ClockIn, week_start, -50),
                    clock(emp, 3, StrictDurationEventKind::ClockOut, week_start, 5),
                ],
                AttendanceDomainError::RepeatedClockIn,
            ),
            (
                "historical repeated clock-in before valid shift",
                vec![
                    clock(emp, 1, StrictDurationEventKind::ClockIn, week_start, -100),
                    clock(emp, 2, StrictDurationEventKind::ClockIn, week_start, -90),
                    clock(emp, 3, StrictDurationEventKind::ClockOut, week_start, -80),
                    clock(emp, 4, StrictDurationEventKind::ClockIn, week_start, 10),
                    clock(emp, 5, StrictDurationEventKind::ClockOut, week_start, 18),
                ],
                AttendanceDomainError::RepeatedClockIn,
            ),
            (
                "leading clock-out before buffer",
                vec![
                    clock(emp, 1, StrictDurationEventKind::ClockOut, week_start, -100),
                    clock(emp, 2, StrictDurationEventKind::ClockIn, week_start, -50),
                    clock(emp, 3, StrictDurationEventKind::ClockOut, week_start, 5),
                ],
                AttendanceDomainError::UnmatchedClockOut,
            ),
            (
                "repeated clock-out after buffer",
                vec![
                    clock(emp, 1, StrictDurationEventKind::ClockIn, week_start, 165),
                    clock(emp, 2, StrictDurationEventKind::ClockOut, week_start, 220),
                    clock(emp, 3, StrictDurationEventKind::ClockOut, week_start, 230),
                ],
                AttendanceDomainError::UnmatchedClockOut,
            ),
            (
                "trailing unclosed clock-in after buffer",
                vec![
                    clock(emp, 1, StrictDurationEventKind::ClockIn, week_start, 10),
                    clock(emp, 2, StrictDurationEventKind::ClockOut, week_start, 18),
                    clock(emp, 3, StrictDurationEventKind::ClockIn, week_start, 300),
                ],
                AttendanceDomainError::OpenClockIn,
            ),
            (
                "interspersed non-clock events cannot hide repeated clock-in",
                vec![
                    clock(emp, 1, StrictDurationEventKind::ClockIn, week_start, -60),
                    clock(emp, 2, StrictDurationEventKind::Other, week_start, -55),
                    clock(emp, 3, StrictDurationEventKind::ClockIn, week_start, -50),
                    clock(emp, 4, StrictDurationEventKind::ClockOut, week_start, 5),
                ],
                AttendanceDomainError::RepeatedClockIn,
            ),
        ];

        for (label, timeline, expected_err) in cases {
            let bounded = select_bounded_events(&timeline, week_start, week_end);
            assert_eq!(
                strict_pair_seconds(&timeline, window).unwrap_err(),
                expected_err,
                "{label}: full timeline error"
            );
            assert_eq!(
                strict_pair_seconds(&bounded, window).unwrap_err(),
                expected_err,
                "{label}: bounded window error"
            );
            assert!(
                week52_hours(&timeline, week_start, week_end).is_err()
                    && week52_hours(&bounded, week_start, week_end).is_err(),
                "{label}: week52_hours parity"
            );
        }
    }

    #[test]
    fn exhaustive_parity_across_all_sequences_up_to_length_seven() {
        let emp = Uuid::from_u128(500);
        let week_start = OffsetDateTime::UNIX_EPOCH + Duration::days(30);
        let week_end = week_start + Duration::days(7);
        let (window_lo, window_hi) = bounded_window(week_start, week_end);
        let window = StrictDurationWindow::new(week_start, week_end).unwrap();

        for len in 1usize..=7 {
            for mask in 0u32..(1u32 << len) {
                for prefix_len in 0..=len {
                    for middle_len in 0..=(len - prefix_len) {
                        let mut timeline = Vec::with_capacity(len);
                        for idx in 0..len {
                            let kind = if (mask >> idx) & 1 == 0 {
                                StrictDurationEventKind::ClockIn
                            } else {
                                StrictDurationEventKind::ClockOut
                            };
                            let offset = if idx < prefix_len {
                                -200 + (idx as i64) * 5
                            } else if idx < prefix_len + middle_len {
                                -10 + ((idx - prefix_len) as i64) * 30
                            } else {
                                240 + ((idx - prefix_len - middle_len) as i64) * 5
                            };
                            timeline.push(clock(emp, (idx + 1) as u128, kind, week_start, offset));
                        }

                        let bounded = select_bounded_events(&timeline, week_start, week_end);
                        let prefix_rows =
                            bounded.iter().filter(|e| e.occurred_at < window_lo).count();
                        let suffix_rows =
                            bounded.iter().filter(|e| e.occurred_at > window_hi).count();
                        assert!(prefix_rows <= 2, "prefix rows must stay bounded");
                        assert!(suffix_rows <= 3, "suffix rows must stay bounded");

                        let full_res = strict_pair_seconds(&timeline, window);
                        let bounded_res = strict_pair_seconds(&bounded, window);
                        assert_eq!(
                            bounded_res, full_res,
                            "parity mismatch for len={len} mask={mask:07b} split=({prefix_len},{middle_len})"
                        );
                        if full_res.is_ok() {
                            assert!(prefix_rows <= 1);
                            assert!(suffix_rows <= 2);
                        }

                        let full_hours = week52_hours(&timeline, week_start, week_end);
                        let bounded_hours = week52_hours(&bounded, week_start, week_end);
                        assert_eq!(bounded_hours.ok(), full_hours.ok());
                    }
                }
            }
        }
    }
}
