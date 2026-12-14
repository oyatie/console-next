// SPDX-License-Identifier: LicenseRef-Proprietary
//! How a day's limit splits worked minutes into overtime.

use super::*;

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
fn a_day_has_one_limit_across_holiday_and_other_work_and_holiday_work_counts_first() {
    let none = plan(DayKind::NoSchedule, None);
    // 8h holiday and 8h other work: the holiday hours fill the day, the rest is overtime.
    let c = classify(&none, entered(&[(0, 480), (H, 480)]));
    assert_eq!(buckets(c.buckets), [(O, 480), (H, 480)]);
    // Holiday work and overtime are both outside the regular hours.
    assert_eq!((c.split, c.outside, c.regular), (480, 960, 0));
    // 5h and 5h: two hours past the day's limit, off the other work.
    let c = classify(&none, entered(&[(0, 300), (H, 300)]));
    assert_eq!(buckets(c.buckets), [(0, 180), (O, 120), (H, 300)]);
    assert_eq!(totals(c.buckets), (300, 120, 0));
    // Past the other work, the excess comes off holiday work, night minutes first.
    let c = classify(&none, entered(&[(N, 60), (H, 480), (H | N, 120)]));
    assert_eq!(
        buckets(c.buckets),
        [(O | N, 60), (H, 480), (H | O | N, 120)]
    );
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
