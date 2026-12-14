// SPDX-License-Identifier: LicenseRef-Proprietary
//! The break a save adds to clock times on a day with no work schedule.

use console_attendance_domain::records::{EntryKind, with_break};
use console_attendance_domain::schedule::{DayKind, DayPlan, Window, break_to_add};

use crate::schedule::universe::Universe;

/// Clock times entered with no break on a day with no work schedule take the least break
/// the dated register asks for. The times are kept as entered; a read takes the break out of
/// the middle of the longest span while the day still has no schedule. Returns the segments
/// and the break added.
pub(super) fn floor_break(
    plan: &DayPlan,
    kind: EntryKind,
    segments: Vec<Window>,
    u: &Universe,
    date: time::Date,
) -> (Vec<Window>, Option<u16>) {
    if kind != EntryKind::Times || plan.kind != DayKind::NoSchedule {
        return (segments, None);
    }
    let worked: u32 = segments.iter().map(|w| u32::from(w.end - w.start)).sum();
    let gaps: u32 = segments
        .windows(2)
        .map(|p| u32::from(p[1].start.saturating_sub(p[0].end)))
        .sum();
    match break_to_add(worked, gaps, &u.floors, date).and_then(|m| u16::try_from(m).ok()) {
        Some(added) if added > 0 && with_break(&segments, added).len() > segments.len() => {
            (segments, Some(added))
        }
        _ => (segments, None),
    }
}
