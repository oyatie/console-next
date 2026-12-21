// SPDX-License-Identifier: LicenseRef-Proprietary
//! The weekly limit on regular work (Labor Standards Act §50①: 40 hours a week). The day's
//! own limit leaves a person who works 9 hours over five days, or 8 hours over six, with
//! regular minutes past 40 hours a week; those minutes are overtime too, and paid as such.

use super::declared::{NIGHT, OVERTIME, shift_minutes};

/// Regular minutes a week holds before the rest are overtime.
pub const WEEKLY_REGULAR_MINUTES: u32 = 2400;

/// The recognition rule that adds the weekly limit to the day's. A month closed under the
/// first rule keeps it, so its pay never changes after the fact.
pub const RECOGNITION_RULE_V2: &str = "ATTENDANCE_RECOGNITION_V2";

/// Moves one week's regular minutes past `limit` into overtime, in the order they were
/// worked. `days` are the week's days in date order (Monday first), each as its eight
/// buckets; a day of an earlier month still counts toward its week. Holiday work is paid
/// as holiday work and never counts toward the limit. Within a day the night minutes move
/// first, as they are the last of a day; either order pays the same, since a minute keeps
/// its night flag.
pub fn reclassify_week(days: &mut [[u32; 8]], limit: u32) {
    let mut counted = 0u32;
    for buckets in days.iter_mut() {
        let regular = buckets[0] + buckets[NIGHT];
        let excess = regular.min((counted + regular).saturating_sub(limit));
        let moved = shift_minutes(buckets, NIGHT, OVERTIME | NIGHT, excess);
        shift_minutes(buckets, 0, OVERTIME, excess - moved);
        counted += regular - excess;
    }
}

#[cfg(test)]
#[path = "weekly_tests.rs"]
mod tests;
