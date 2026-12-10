// SPDX-License-Identifier: LicenseRef-Proprietary
//! Exact integer-minute planned-vs-actual attendance evaluation.
//!
//! Computes scheduled minutes, actual recognised worked minutes, overtime
//! minutes, statutory night-work minutes (LSA §56③: 22:00..06:00 KST),
//! holiday work minutes, and signed variance minutes with zero floating point.

use crate::records::{IntervalCategory, Minutes, Recognition, RecognitionInterval, scheduled};
use crate::schedule::{DayKind, DayPlan, Window};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlannedVsActual {
    pub scheduled_minutes: u32,
    pub actual_worked_minutes: u32,
    pub overtime_minutes: u32,
    pub night_minutes: u32,
    pub holiday_minutes: u32,
    pub variance_minutes: i32,
}

/// Statutory night-work bitmask in minutes of the work date (`22:00..06:00` KST):
/// `[0..360)`, `[1320..1800)`, and `[2760..2880)`.
#[must_use]
pub fn night_work_mask() -> Minutes {
    Minutes::of(&[
        Window { start: 0, end: 360 },
        Window {
            start: 1320,
            end: 1800,
        },
        Window {
            start: 2760,
            end: 2880,
        },
    ])
}

/// Computes exact integer-minute planned-vs-actual metrics from a resolved plan,
/// recognition totals, and classified intervals.
#[must_use]
pub fn compute_planned_vs_actual(
    plan: &DayPlan,
    recognition: &Recognition,
    intervals: &[RecognitionInterval],
) -> PlannedVsActual {
    let scheduled_minutes = if plan.kind == DayKind::Work {
        plan.shift
            .as_ref()
            .map_or(0, |shift| scheduled(shift).count())
    } else {
        0
    };
    let actual_worked_minutes = recognition.recognised;

    let mut overtime_minutes = 0u32;
    let mut holiday_minutes = 0u32;
    let mut recognised_windows = Vec::new();
    for interval in intervals {
        if !interval.recognised {
            continue;
        }
        recognised_windows.push(Window {
            start: interval.start,
            end: interval.end,
        });
        match interval.category {
            IntervalCategory::Overtime => overtime_minutes += interval.minutes,
            IntervalCategory::Holiday => holiday_minutes += interval.minutes,
            _ => {}
        }
    }
    let night_minutes = Minutes::of(&recognised_windows)
        .and(night_work_mask())
        .count();
    let actual_i32 = i32::try_from(actual_worked_minutes).unwrap_or(i32::MAX);
    let scheduled_i32 = i32::try_from(scheduled_minutes).unwrap_or(i32::MAX);
    let variance_minutes = actual_i32.saturating_sub(scheduled_i32);

    PlannedVsActual {
        scheduled_minutes,
        actual_worked_minutes,
        overtime_minutes,
        night_minutes,
        holiday_minutes,
        variance_minutes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::recognise;
    use crate::schedule::Shift;

    fn day_shift() -> Shift {
        Shift {
            start: 9 * 60,
            end: 18 * 60,
            breaks: vec![Window {
                start: 12 * 60,
                end: 13 * 60,
            }],
        }
    }

    #[test]
    fn computes_exact_scheduled_overtime_night_and_variance_minutes() {
        let plan = DayPlan {
            kind: DayKind::Work,
            shift: Some(day_shift()),
            holiday_name: None,
            holiday_work: false,
            slot_code: None,
        };
        // Worked 09:00..23:30 (14.5h span - 1h break = 810m actual; 480m scheduled;
        // 330m overtime; 90m night from 22:00..23:30; variance = +330m).
        let recorded = [Window {
            start: 9 * 60,
            end: 23 * 60 + 30,
        }];
        let rec = recognise(&recorded, plan.shift.as_ref(), plan.kind, &[], &[], &[]);
        let pva = compute_planned_vs_actual(&plan, &rec, &rec.intervals);
        assert_eq!(pva.scheduled_minutes, 480);
        assert_eq!(pva.actual_worked_minutes, 810);
        assert_eq!(pva.overtime_minutes, 330);
        assert_eq!(pva.night_minutes, 90);
        assert_eq!(pva.holiday_minutes, 0);
        assert_eq!(pva.variance_minutes, 330);
    }

    #[test]
    fn holiday_work_and_shortfall_compute_exact_minutes() {
        let holiday_plan = DayPlan {
            kind: DayKind::PublicHoliday,
            shift: None,
            holiday_name: Some("Holiday".into()),
            holiday_work: true,
            slot_code: None,
        };
        let rec = recognise(
            &[Window {
                start: 10 * 60,
                end: 14 * 60,
            }],
            None,
            holiday_plan.kind,
            &[],
            &[],
            &[],
        );
        let pva = compute_planned_vs_actual(&holiday_plan, &rec, &rec.intervals);
        assert_eq!(pva.scheduled_minutes, 0);
        assert_eq!(pva.actual_worked_minutes, 240);
        assert_eq!(pva.holiday_minutes, 240);
        assert_eq!(pva.variance_minutes, 240);

        let work_plan = DayPlan {
            kind: DayKind::Work,
            shift: Some(day_shift()),
            holiday_name: None,
            holiday_work: false,
            slot_code: None,
        };
        // Arrived 30m late (09:30..18:00 -> 450m worked vs 480m scheduled = -30m variance)
        let short = recognise(
            &[Window {
                start: 9 * 60 + 30,
                end: 18 * 60,
            }],
            work_plan.shift.as_ref(),
            work_plan.kind,
            &[],
            &[],
            &[],
        );
        let pva_short = compute_planned_vs_actual(&work_plan, &short, &short.intervals);
        assert_eq!(pva_short.scheduled_minutes, 480);
        assert_eq!(pva_short.actual_worked_minutes, 450);
        assert_eq!(pva_short.variance_minutes, -30);
    }
}
