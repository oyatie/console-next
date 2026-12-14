// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use crate::records::{
    EntryKind, compute_planned_vs_actual, evaluate_with_decisions, resolve_hours,
};
use crate::schedule::{Shift, Window};

const H: usize = HOLIDAY;
const O: usize = OVERTIME;
const N: usize = NIGHT;

fn w(start: u16, end: u16) -> Window {
    Window { start, end }
}

fn plan(kind: DayKind, shift: Option<Shift>) -> DayPlan {
    DayPlan {
        kind,
        shift,
        slot_code: None,
        holiday_name: None,
        holiday_work: false,
    }
}

fn day_shift() -> Shift {
    Shift {
        start: 540,
        end: 1080,
        breaks: vec![w(720, 780)],
    }
}

fn work() -> DayPlan {
    plan(DayKind::Work, Some(day_shift()))
}

/// Buckets as entered: `(flags, minutes)` pairs.
fn entered(lines: &[(usize, u16)]) -> Declared {
    let mut d = Declared::default();
    for (flags, minutes) in lines {
        d.work[*flags] += minutes;
    }
    d
}

/// The non-zero classified buckets.
fn buckets(b: [u32; 8]) -> Vec<(usize, u32)> {
    (0..8).filter(|i| b[*i] > 0).map(|i| (i, b[i])).collect()
}

/// Flag totals: holiday, overtime, night.
fn totals(b: [u32; 8]) -> (u32, u32, u32) {
    (sum_flag(&b, H), sum_flag(&b, O), sum_flag(&b, N))
}

#[test]
fn a_ten_hour_holiday_whose_last_two_hours_are_at_night_is_8h_holiday_and_2h_holiday_overtime_night()
 {
    for kind in [DayKind::PublicHoliday, DayKind::NoSchedule] {
        // Entered as 8h holiday then 2h holiday at night, in either order.
        for lines in [[(H, 480), (H | N, 120)], [(H | N, 120), (H, 480)]] {
            let c = classify(&plan(kind, None), entered(&lines));
            assert_eq!(buckets(c.buckets), [(H, 480), (H | O | N, 120)]);
            assert_eq!(totals(c.buckets), (600, 120, 120));
            assert_eq!((c.split, c.outside, c.holiday), (120, 600, true));
        }
    }
}

#[test]
fn a_ten_hour_holiday_is_8h_holiday_and_2h_holiday_overtime_and_holiday_overtime_is_never_entered()
{
    let holiday = plan(DayKind::WeeklyHoliday, None);
    let c = classify(&holiday, entered(&[(H, 600)]));
    assert_eq!(buckets(c.buckets), [(H, 480), (H | O, 120)]);
    // Overtime entered on 6 hours of holiday work is not overtime: the limit decides.
    let c = classify(&holiday, entered(&[(H, 240), (H | O, 120)]));
    assert_eq!(buckets(c.buckets), [(H, 360)]);
    // Plain hours on a planned holiday are holiday work.
    let c = classify(&holiday, entered(&[(0, 480), (O, 120)]));
    assert_eq!(buckets(c.buckets), [(H, 480), (H | O, 120)]);
}

#[test]
fn work_past_the_limit_splits_into_overtime_night_minutes_first() {
    let none = plan(DayKind::NoSchedule, None);
    let c = classify(&none, entered(&[(0, 600)]));
    assert_eq!(buckets(c.buckets), [(0, 480), (O, 120)]);
    assert_eq!((c.split, c.outside, c.regular), (120, 120, 480));
    let c = classify(&none, entered(&[(0, 480), (N, 120)]));
    assert_eq!(buckets(c.buckets), [(0, 480), (O | N, 120)]);
    // Overtime entered stays overtime and is not a split.
    let c = classify(&none, entered(&[(0, 480), (O, 120)]));
    assert_eq!((buckets(c.buckets), c.split), (vec![(0, 480), (O, 120)], 0));
    // A planned work day's limit is its contractual minutes.
    let short = plan(
        DayKind::Work,
        Some(Shift {
            start: 540,
            end: 960,
            breaks: vec![],
        }),
    );
    let c = classify(&short, entered(&[(0, 480)]));
    assert_eq!(buckets(c.buckets), [(0, 420), (O, 60)]);
    assert_eq!((c.outside, c.shortfall), (60, 0));
    let c = classify(&work(), entered(&[(0, 360)]));
    assert_eq!((c.outside, c.shortfall), (0, 120));
}

#[test]
fn a_rest_day_is_not_holiday_work_but_still_needs_an_approval() {
    let rest = plan(DayKind::RestDay, None);
    let c = classify(&rest, entered(&[(H, 600)]));
    assert_eq!(buckets(c.buckets), [(0, 480), (O, 120)]);
    assert_eq!((c.outside, c.holiday), (600, true));
    // The minutes entered as holiday work are kept and named, never silently read as plain.
    assert_eq!((c.not_holiday, c.split), (600, 120));
    assert_eq!(classify(&rest, entered(&[(0, 480)])).not_holiday, 0);
    let sunday = plan(DayKind::WeeklyHoliday, None);
    assert_eq!(classify(&sunday, entered(&[(H, 480)])).not_holiday, 0);
    // Holiday work entered on a day later planned as work counts as plain hours.
    let c = classify(&work(), entered(&[(H, 480)]));
    assert_eq!(buckets(c.buckets), [(0, 480)]);
}

#[test]
fn approvals_count_in_minutes_prior_first_and_never_beyond_the_outside_hours() {
    let (recorded, r) = evaluate_declared(&work(), entered(&[(0, 480), (O | N, 120)]), 0, 0);
    assert_eq!(recorded, Recorded::Declared { holiday: false });
    assert_eq!(
        (r.recorded, r.recognised, r.regular, r.outside_scheduled),
        (600, 600, 480, 120)
    );
    assert_eq!((r.excess_open, r.approved), (120, 0));
    let (_, r) = evaluate_declared(&work(), entered(&[(0, 480), (O, 120)]), 90, 60);
    assert_eq!(
        (r.prior_approved, r.post_approved, r.excess_open),
        (90, 30, 0)
    );
    assert_eq!((r.approved, r.approval_unused), (120, 30));
    let (recorded, r) =
        evaluate_declared(&plan(DayKind::RestDay, None), entered(&[(0, 480)]), 0, 0);
    assert_eq!(recorded, Recorded::Declared { holiday: true });
    assert_eq!(r.excess_open, 480);
    assert!(r.intervals.is_empty(), "no clock times are invented");
}

#[test]
fn late_early_and_away_are_as_entered_and_an_unexplained_shortfall_is_away() {
    let d = Declared {
        late: 30,
        ..entered(&[(0, 450)])
    };
    let (_, r) = evaluate_declared(&work(), d, 0, 0);
    assert_eq!((r.late_in, r.early_out, r.away), (30, 0, 0));
    let (_, r) = evaluate_declared(&work(), entered(&[(0, 420)]), 0, 0);
    assert_eq!((r.late_in, r.early_out, r.away), (0, 0, 60));
    let d = Declared {
        early: 20,
        away: 10,
        rest: 60,
        ..entered(&[(0, 450)])
    };
    let (_, r) = evaluate_declared(&work(), d, 0, 0);
    assert_eq!((r.late_in, r.early_out, r.away), (0, 20, 10));
}

#[test]
fn clock_times_on_a_holiday_classify_into_the_same_buckets_as_hours() {
    // 13:00-24:00 with an hour's break at 18:00: 10 hours, the last 2 past 8 and at night.
    let holiday = plan(DayKind::PublicHoliday, None);
    let segments = [w(780, 1080), w(1140, 1440)];
    let (_, r) = evaluate_with_decisions(
        &holiday,
        Some(EntryKind::Times),
        &segments,
        (&[], &[], &[]),
        true,
    );
    let timed = compute_planned_vs_actual(&holiday, &r, &r.intervals);
    let typed = declared_planned_vs_actual(&holiday, entered(&[(H, 480), (H | N, 120)]));
    assert_eq!(buckets(timed.buckets), [(H, 480), (H | O | N, 120)]);
    assert_eq!(timed.buckets, typed.buckets);
    assert_eq!(
        (
            timed.holiday_minutes,
            timed.overtime_minutes,
            timed.night_minutes
        ),
        (600, 120, 120)
    );
}

#[test]
fn a_night_shift_from_22_to_07_with_a_typed_hours_break_is_8h_of_which_7h_at_night() {
    let night = plan(
        DayKind::Work,
        Some(Shift {
            start: 1320,
            end: 1860,
            breaks: vec![w(1560, 1620)],
        }),
    );
    // The typed hour sits in the middle of the span: 02:00-03:00.
    let segments = [w(1320, 1560), w(1620, 1860)];
    let (_, r) = evaluate_with_decisions(
        &night,
        Some(EntryKind::Times),
        &segments,
        (&[], &[], &[]),
        true,
    );
    assert_eq!(
        (r.recognised, r.regular, r.excess_open, r.away),
        (480, 480, 0, 0)
    );
    let pva = compute_planned_vs_actual(&night, &r, &r.intervals);
    assert_eq!(buckets(pva.buckets), [(0, 60), (N, 420)]);
}

#[test]
fn a_typed_break_replaces_the_scheduled_one_and_its_shortfall_or_surplus_shows() {
    // A 30-minute break at 12:00 on a 09-18 day with an hour's break: 30 minutes outside.
    let (_, r) = evaluate_with_decisions(
        &work(),
        Some(EntryKind::Times),
        &[w(540, 720), w(750, 1080)],
        (&[], &[], &[]),
        true,
    );
    assert_eq!(
        (r.recognised, r.regular, r.outside_scheduled, r.away),
        (510, 480, 30, 0)
    );
    // Without the typed break the schedule's hour comes off as before.
    let (_, r) = evaluate_with_decisions(
        &work(),
        Some(EntryKind::Times),
        &[w(540, 720), w(750, 1080)],
        (&[], &[], &[]),
        false,
    );
    assert_eq!(
        (r.recognised, r.regular, r.outside_scheduled),
        (480, 480, 0)
    );
}

#[test]
fn times_with_no_schedule_and_a_typed_break_count_only_the_time_worked() {
    let none = plan(DayKind::NoSchedule, None);
    let (_, r) = evaluate_with_decisions(
        &none,
        Some(EntryKind::Times),
        &[w(540, 780), w(840, 1080)],
        (&[], &[], &[]),
        true,
    );
    assert_eq!((r.recognised, r.outside_scheduled), (480, 0));
    let pva = compute_planned_vs_actual(&none, &r, &r.intervals);
    assert_eq!(buckets(pva.buckets), [(0, 480)]);
}

#[test]
fn entered_hours_are_refused_on_a_future_day_as_holiday_on_a_work_day_and_over_a_day() {
    let code = |p: &DayPlan, future: bool, d: Declared| {
        resolve_hours(p, future, d).map_or_else(|e| e.code(), |_| "ok")
    };
    let none = plan(DayKind::NoSchedule, None);
    assert_eq!(code(&none, false, entered(&[(H | N, 60)])), "ok");
    assert_eq!(code(&none, true, entered(&[(0, 60)])), "future_date");
    assert_eq!(
        code(&work(), false, entered(&[(H, 60)])),
        "declared_contradicts_plan"
    );
    assert_eq!(
        code(&none, false, entered(&[(0, 1000), (O, 441)])),
        "hours_over_day"
    );
    assert_eq!(
        code(
            &none,
            false,
            Declared {
                rest: 60,
                ..Declared::default()
            }
        ),
        "entry_unreadable"
    );
}

#[test]
fn the_stored_shape_is_the_non_zero_keys_and_refuses_unknown_ones() {
    let d = Declared {
        rest: 60,
        late: 5,
        ..entered(&[(0, 480), (O | N, 120)])
    };
    assert_eq!(
        serde_json::to_value(d).unwrap(),
        serde_json::json!({"plain": 480, "overtime_night": 120, "break": 60, "late": 5})
    );
    assert_eq!(
        serde_json::from_value::<Declared>(serde_json::to_value(d).unwrap()).unwrap(),
        d
    );
    assert!(serde_json::from_value::<Declared>(serde_json::json!({"work": 1})).is_err());
    assert!(!entered(&[]).is_valid());
    assert!(entered(&[(H, 1440)]).is_valid());
    assert!(!entered(&[(H, 1440), (0, 1)]).is_valid());
    let typed = Hours {
        work: Some(480),
        overtime: 120,
        holiday: false,
        night: 150,
    };
    assert_eq!(
        Declared::of(typed, 480),
        entered(&[(0, 450), (N, 30), (O | N, 120)])
    );
    let holiday = Hours {
        holiday: true,
        ..typed
    };
    assert_eq!(
        Declared::of(holiday, 480),
        entered(&[(H, 450), (H | N, 150)])
    );
}
