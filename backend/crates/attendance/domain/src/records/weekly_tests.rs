// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use crate::records::declared::{HOLIDAY, sum_flag};

fn day(plain: u32, night: u32) -> [u32; 8] {
    let mut b = [0; 8];
    b[0] = plain;
    b[NIGHT] = night;
    b
}

fn regular(b: &[u32; 8]) -> u32 {
    b[0] + b[NIGHT]
}

#[test]
fn six_eight_hour_days_make_the_sixth_day_overtime() {
    let mut week = [day(480, 0); 6];
    reclassify_week(&mut week, WEEKLY_REGULAR_MINUTES);
    for d in &week[..5] {
        assert_eq!(*d, day(480, 0));
    }
    assert_eq!(week[5][0], 0);
    assert_eq!(week[5][OVERTIME], 480);
}

#[test]
fn nine_hours_over_five_days_is_unchanged_when_the_day_already_made_the_ninth_overtime() {
    // The schedule's 8 hours stay regular; the day's limit already made the ninth overtime.
    let mut b = day(480, 0);
    b[OVERTIME] = 60;
    let mut week = [b; 5];
    reclassify_week(&mut week, WEEKLY_REGULAR_MINUTES);
    assert_eq!(week, [b; 5]);
}

#[test]
fn a_partial_day_crossing_the_limit_splits_and_night_moves_first() {
    // 4 days of 9:00-18:00 (480 each), then 09:00-23:00 less an hour's break: 720 plain + 60 night.
    let mut week = [
        day(480, 0),
        day(480, 0),
        day(480, 0),
        day(480, 0),
        day(720, 60),
    ];
    reclassify_week(&mut week, WEEKLY_REGULAR_MINUTES);
    // 1,920 before day five: 480 regular remain, 300 move; the 60 night minutes move first.
    assert_eq!(week[4][OVERTIME | NIGHT], 60);
    assert_eq!(week[4][OVERTIME], 240);
    assert_eq!(regular(&week[4]), 480);
}

#[test]
fn holiday_work_never_counts_toward_the_weekly_limit() {
    let mut sunday = [0; 8];
    sunday[HOLIDAY] = 480;
    let mut week = [
        day(480, 0),
        day(480, 0),
        day(480, 0),
        day(480, 0),
        day(480, 0),
        sunday,
    ];
    let before = week;
    reclassify_week(&mut week, WEEKLY_REGULAR_MINUTES);
    assert_eq!(week, before);
}

#[test]
fn every_week_keeps_its_minutes_and_its_night_and_holds_no_more_regular_than_the_limit() {
    // Every week of seven days drawn from these day shapes, exhaustively for three of them and
    // in rotation for the rest: 7^3 * 7 weeks, each checked against the invariants.
    let shapes = [
        day(0, 0),
        day(240, 0),
        day(480, 0),
        day(420, 60),
        day(600, 120),
        day(0, 480),
        {
            let mut b = day(300, 0);
            b[OVERTIME] = 90;
            b[HOLIDAY | NIGHT] = 30;
            b
        },
    ];
    for a in &shapes {
        for b in &shapes {
            for c in &shapes {
                for rot in 0..shapes.len() {
                    let mut week = [
                        *a,
                        *b,
                        *c,
                        shapes[rot],
                        shapes[(rot + 1) % 7],
                        shapes[(rot + 2) % 7],
                        shapes[(rot + 3) % 7],
                    ];
                    let before = week;
                    reclassify_week(&mut week, WEEKLY_REGULAR_MINUTES);
                    for (x, y) in before.iter().zip(&week) {
                        assert_eq!(x.iter().sum::<u32>(), y.iter().sum::<u32>(), "minutes kept");
                        assert_eq!(sum_flag(x, NIGHT), sum_flag(y, NIGHT), "night kept");
                        assert_eq!(
                            sum_flag(x, HOLIDAY),
                            sum_flag(y, HOLIDAY),
                            "holiday untouched"
                        );
                        assert!(
                            sum_flag(y, OVERTIME) >= sum_flag(x, OVERTIME),
                            "never less overtime"
                        );
                    }
                    let regular_total: u32 = week.iter().map(regular).sum();
                    let regular_before: u32 = before.iter().map(regular).sum();
                    assert_eq!(regular_total, regular_before.min(WEEKLY_REGULAR_MINUTES));
                    // Work order: once a day has moved minutes, every later day's regular work moved too.
                    let first_moved = week
                        .iter()
                        .zip(&before)
                        .position(|(y, x)| regular(y) < regular(x));
                    if let Some(i) = first_moved {
                        assert!(week[i + 1..].iter().all(|d| regular(d) == 0));
                    }
                    let mut again = week;
                    reclassify_week(&mut again, WEEKLY_REGULAR_MINUTES);
                    assert_eq!(again, week, "applying the rule twice changes nothing");
                }
            }
        }
    }
}

#[test]
fn a_thirty_hour_part_time_week_worked_for_thirty_five_hours_has_five_hours_of_overtime() {
    // A part-time contract's weekly scheduled minutes are its limit: 7 hours on 5 days.
    let mut week = [day(420, 0); 5];
    reclassify_week(&mut week, 1800);
    let overtime: u32 = week.iter().map(|d| d[OVERTIME]).sum();
    assert_eq!((overtime, week[4][0], week[3][0]), (300, 120, 420));
}

#[test]
fn one_day_against_a_daily_limit_moves_its_excess_night_first() {
    // A part-time contract's 6 daily hours: a 7-hour day with 30 night minutes.
    let mut one = [day(390, 30)];
    reclassify_week(&mut one, 360);
    assert_eq!(one[0], {
        let mut b = day(360, 0);
        b[OVERTIME | NIGHT] = 30;
        b[OVERTIME] = 30;
        b
    });
}
