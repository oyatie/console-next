// SPDX-License-Identifier: LicenseRef-Proprietary
//! Where a clock-in with no clock-out stands. Every minute counts from midnight of its work date.

use super::{EntryKind, Mark};

/// How long past the planned end a person may still be at work, however long the shift.
const LATE_OUT_MINUTES: u32 = 240;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenClockIn {
    /// Before the planned end of the shift it belongs to, or leaving late.
    AtWork,
    /// Later than anybody leaves that shift; a clock-out still closes it.
    MissingOut,
    /// Too long ago to clock out of: the next record is a new clock-in.
    Over,
}

/// `planned_end`: the shift and the overtime approved after it. A clock-in no plan covers is held
/// to `long_span`, the stretch that is not recorded without asking.
#[must_use]
pub fn open_clock_in(
    clock_in: u16,
    planned_end: Option<u16>,
    long_span: u32,
    now: i64,
) -> OpenClockIn {
    let long = u32::from(clock_in) + long_span;
    let planned = planned_end.filter(|end| *end > clock_in);
    let leaving = planned.map_or(long, |end| u32::from(end) + LATE_OUT_MINUTES);
    if now < leaving.into() {
        OpenClockIn::AtWork
    } else if now < long.max(leaving).into() {
        OpenClockIn::MissingOut
    } else {
        OpenClockIn::Over
    }
}

/// Whether the day's record says the person is at work: clocked in, and no clock-out missed so far.
/// The day board, its groups and the month close all count them by this.
#[must_use]
pub fn at_work(kind: Option<EntryKind>, marks: &[Mark]) -> bool {
    kind == Some(EntryKind::ClockInOnly) && !marks.contains(&Mark::MissingOut)
}

#[cfg(test)]
mod tests {
    use super::*;
    use OpenClockIn::{AtWork, MissingOut, Over};

    #[test]
    fn an_open_clock_in_is_judged_by_the_planned_end_of_its_shift() {
        const DAY: i64 = 1440;
        for (clock_in, planned_end, now, stands) in [
            // 08:00-17:00: leaving late is still work until nine, missing until midnight, gone the next morning.
            (480, Some(1020), 1020, AtWork),
            (480, Some(1020), 1259, AtWork),
            (480, Some(1020), 1260, MissingOut),
            (480, Some(1020), DAY - 1, MissingOut),
            (480, Some(1020), DAY + 480, Over),
            // 22:00-07:00: still at work after midnight, and missing from eleven.
            (1320, Some(1860), DAY + 120, AtWork),
            (1320, Some(1860), DAY + 659, AtWork),
            (1320, Some(1860), DAY + 660, MissingOut),
            (1320, Some(1860), DAY + 1320, Over),
            // Two hours of overtime approved after the shift.
            (480, Some(1140), 1379, AtWork),
            // A full day's duty, longer than the stretch that needs asking.
            (480, Some(1920), DAY + 479, AtWork),
            (480, Some(1920), DAY + 719, AtWork),
            (480, Some(1920), DAY + 720, Over),
            // No plan, or one that ended before the clock-in, says nothing about it.
            (1320, None, DAY + 120, AtWork),
            (1320, Some(1020), DAY + 120, AtWork),
            (480, None, DAY, Over),
        ] {
            assert_eq!(
                open_clock_in(clock_in, planned_end, 960, now),
                stands,
                "in {clock_in}, planned {planned_end:?}, now {now}"
            );
        }
    }
}
