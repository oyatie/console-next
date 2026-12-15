// SPDX-License-Identifier: LicenseRef-Proprietary
//! The draft's attendance gate: the period's timesheet blocks a draft it cannot support.
use super::{AttendanceSummary, Date};

/// Weekdays in the period — the working days a full month could have.
///
/// Public holidays are NOT modelled and neither are the contract's own
/// prescribed working days, so this OVER-counts in any month carrying a public
/// holiday. That is the only direction it is allowed to err: over-counting
/// makes the blocker fire on a timesheet that was actually complete, while
/// under-counting would let a short month pass as full. The draft is allowed to
/// refuse too often; it is not allowed to look finished on data it never read.
// weekday count, not a working-day calendar. Replace with the public holiday
// table and the contract's prescribed working days when this stops gating and
// starts prorating.
pub(super) fn expected_working_days(period_start: Date, period_end: Date) -> i64 {
    core::iter::successors(Some(period_start), |day| day.next_day())
        .take_while(|day| *day <= period_end)
        .filter(|day| day.weekday().number_days_from_monday() < 5)
        .count() as i64
}

/// `ATTENDANCE_INCOMPLETE` when the period's timesheet cannot support a payslip.
///
/// Two conditions, both readable straight off the stored records:
///  * **fewer worked days than the period has working days** — including the
///    zero-record extreme. A month with 12 of 23 days recorded is not "absent",
///    but it is not a full month either, and the earnings line asserts full
///    attendance;
///  * **unbalanced punches** — a CLOCK_IN without its CLOCK_OUT is an open or
///    missing shift, and Labor Standards Act Article 56's overtime, night and
///    holiday premiums (the next increment) are derived from exactly those
///    pairs.
///
/// Deliberately NOT a figure. This slice does not prorate by day and does not
/// invent a proration from `worked_days`; it refuses, and names why. Silently
/// computing a full month on a partial timesheet is the failure this prevents.
pub(super) fn attendance_blocker(attendance: &AttendanceSummary) -> Option<String> {
    let AttendanceSummary {
        period_start,
        period_end,
        worked_days,
        clock_in_events,
        clock_out_events,
    } = *attendance;
    let expected = expected_working_days(period_start, period_end);
    if worked_days < expected {
        return Some(format!(
            "ATTENDANCE_INCOMPLETE: 기록된 근무일이 기간의 소정근로일에 미달한다 \
             (worked_days={worked_days}, expected_working_days={expected}, \
             clock_in={clock_in_events}, clock_out={clock_out_events}) \
             — 완전출근을 가정하지 않고 일할계산도 하지 않는다"
        ));
    }
    if clock_in_events != clock_out_events {
        return Some(format!(
            "ATTENDANCE_INCOMPLETE: 출근·퇴근 기록 수가 일치하지 않는다 \
             (worked_days={worked_days}, clock_in={clock_in_events}, \
             clock_out={clock_out_events})"
        ));
    }
    None
}
