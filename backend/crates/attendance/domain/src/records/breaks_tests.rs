// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
use crate::records::{
    HalfLeave, IntervalReason, Recognition, compute_planned_vs_actual, moved_breaks,
    recognise_as_taken, resolve_value, with_break, words::words,
};
use crate::schedule::{DayKind, DayPlan, Shift, Window};

/// The break word on its own in a day of times.
fn with_break_word(times: &str, taken: &str) -> String {
    format!("{times} {} {taken}", words().break_mark[1])
}

fn w(start: u16, end: u16) -> Window {
    Window { start, end }
}

/// 09:00-18:00 with a break 12:00-13:00.
fn office() -> Shift {
    Shift {
        start: 540,
        end: 1080,
        breaks: vec![w(720, 780)],
    }
}

/// 22:00-07:00 with a break 02:00-03:00.
fn night() -> Shift {
    Shift {
        start: 1320,
        end: 1860,
        breaks: vec![w(1560, 1620)],
    }
}

/// A typed value on a day of `kind` planned as `shift`.
fn on(kind: DayKind, shift: Option<&Shift>, value: &str) -> Recognition {
    on_half(kind, shift, value, None)
}

/// The times of a value and the minutes they leave out themselves, on a day of `kind`.
fn typed_on(kind: DayKind, shift: Option<&Shift>, value: &str) -> (Vec<Window>, Option<u16>) {
    let plan = DayPlan {
        kind,
        shift: shift.cloned(),
        holiday_work: kind != DayKind::Work && shift.is_some(),
        ..DayPlan::unscheduled(None)
    };
    let read = resolve_value(value, &plan, false, 960, false, true);
    assert!(read.is_ok(), "{value}: {read:?}");
    let (_, segments, _, gap) = read.unwrap();
    (segments, gap)
}

fn on_half(
    kind: DayKind,
    shift: Option<&Shift>,
    value: &str,
    half: Option<HalfLeave>,
) -> Recognition {
    let (segments, gap) = typed_on(kind, shift, value);
    recognise_as_taken((&segments, gap, half), shift, kind, &[], &[], &[])
}

/// Hours paid, overtime nobody has decided, and time away, in minutes.
fn read(shift: &Shift, value: &str) -> (u32, u32, u32) {
    let r = on(DayKind::Work, Some(shift), value);
    assert_eq!((r.late_in, r.early_out), (0, 0), "{value}");
    (r.recognised, r.excess_open, r.away)
}

#[test]
fn a_break_typed_with_the_times_replaces_the_planned_one() {
    for (value, day) in [
        ("9-18", (480, 0, 0)),
        ("=", (480, 0, 0)),
        ("9-18/60", (480, 0, 0)),
        ("9-18/30", (510, 30, 0)),
        ("9-18/90", (450, 0, 30)),
        ("9-18/0", (540, 60, 0)),
        // What is longer than planned was a break in the overtime, not in the shift.
        ("9-19/90", (510, 30, 0)),
        ("9-22/90", (690, 210, 0)),
        ("7-18/90", (570, 90, 0)),
        ("7-20/240", (540, 60, 0)),
        ("9-19/150", (450, 0, 30)),
    ] {
        assert_eq!(read(&office(), value), day, "{value}");
    }
}

#[test]
fn a_gap_near_the_planned_break_is_the_break_as_taken() {
    for (value, day) in [
        ("9-12,13-18", (480, 0, 0)),
        ("9-12,12:30-18", (510, 30, 0)),
        ("9-12,14-18", (420, 0, 60)),
        ("9-11:30,13:30-18", (420, 0, 60)),
        // Taken later or earlier than planned, it is still the one hour of break.
        ("9-13,14-18", (480, 0, 0)),
        ("9-11:30,12:30-18", (480, 0, 0)),
        ("9-13,13:30-18", (510, 30, 0)),
        ("9-13,15-18", (420, 0, 60)),
        // A gap elsewhere is time away: the planned break still comes off.
        ("9-15,16-18", (420, 0, 60)),
        ("9-12,13-15,16-18", (420, 0, 60)),
        ("9-12,12:30-15,16-18", (450, 30, 60)),
        // A clocked lunch need not meet the planned one: up to 30 minutes off is still it.
        ("9-13:01,14:01-18", (480, 0, 0)),
        ("9-10:59,11:59-18", (480, 0, 0)),
        ("9-13:30,14:30-18", (480, 0, 0)),
        ("9-13:31,14:31-18", (420, 0, 60)),
        ("9-10:30,11:30-18", (480, 0, 0)),
        ("9-10:29,11:29-18", (420, 0, 60)),
        // No minutes between two spans is no gap.
        ("9-12,12-18", (480, 0, 0)),
    ] {
        assert_eq!(read(&office(), value), day, "{value}");
    }
}

#[test]
fn the_worked_break_shows_where_it_is_open_overtime() {
    let open = |value: &str| {
        let r = on(DayKind::Work, Some(&office()), value);
        r.intervals
            .iter()
            .filter(|i| i.reason_code == IntervalReason::OpenOvertime)
            .map(|i| (i.start, i.end))
            .collect::<Vec<_>>()
    };
    assert_eq!(open("9-18/30"), [(750, 780)]);
    assert_eq!(open("9-12,12:30-18"), [(750, 780)]);
    assert_eq!(open("9-18/0"), [(720, 780)]);
    assert_eq!(open("9-18/90"), []);
}

#[test]
fn a_typed_length_lies_in_the_longest_planned_break_first() {
    let worked = |shift: &Shift, value: &str| {
        let mut spans: Vec<(u16, u16)> = Vec::new();
        for i in on(DayKind::Work, Some(shift), value).intervals {
            match spans.last_mut() {
                Some(last) if last.1 == i.start => last.1 = i.end,
                _ => spans.push((i.start, i.end)),
            }
        }
        spans
    };
    let two = Shift {
        breaks: vec![w(600, 615), w(720, 780)],
        ..office()
    };
    assert_eq!(worked(&two, "9-18/60"), [(540, 720), (780, 1080)]);
    // More than was planned runs on after it, and what the day does not hold comes before.
    assert_eq!(worked(&office(), "9-18/90"), [(540, 720), (810, 1080)]);
    assert_eq!(worked(&office(), "9-14/240"), [(540, 600)]);
    assert_eq!(worked(&office(), "9-12:30/60"), [(540, 690)]);
}

#[test]
fn a_night_shift_takes_its_break_after_midnight() {
    for (value, day) in [
        ("22-7", (480, 0, 0)),
        ("22-7/60", (480, 0, 0)),
        ("22-7/30", (510, 30, 0)),
        ("22-2,3-7+", (480, 0, 0)),
        ("22-2,2:30-7+", (510, 30, 0)),
        ("22-7/0", (540, 60, 0)),
    ] {
        assert_eq!(read(&night(), value), day, "{value}");
    }
}

#[test]
fn one_typed_length_stands_for_all_the_planned_breaks() {
    // 10:00-10:15, 12:00-13:00 and 15:00-15:15: 7:30 of work.
    let three = Shift {
        breaks: vec![w(600, 615), w(720, 780), w(900, 915)],
        ..office()
    };
    assert_eq!(read(&three, "9-18"), (450, 0, 0));
    assert_eq!(read(&three, "9-18/90"), (450, 0, 0));
    // The longest break first: an hour is lunch, and both short breaks were worked.
    assert_eq!(read(&three, "9-18/60"), (480, 30, 0));
    assert_eq!(read(&three, "9-18/120"), (420, 0, 30));
    // A gap replaces only the break it touches, or else the one nearest to it.
    assert_eq!(read(&three, "9-12,12:30-18"), (480, 30, 0));
    assert_eq!(read(&three, "9-10:45,11:45-18"), (450, 0, 0));
    let coffee = Shift {
        breaks: vec![w(720, 780), w(795, 810)],
        ..office()
    };
    assert_eq!(read(&coffee, "9-12,13-18"), (465, 0, 0));
}

#[test]
fn half_a_day_of_leave_takes_the_worked_break_before_overtime() {
    use HalfLeave::{Am, Pm};
    // Regular, open overtime, and what is missing from the day, the four hours of leave included.
    for (half, value, day) in [
        (Pm, "9-13:30/30", (240, 0, 240)),
        (Pm, "9-13/0", (240, 0, 240)),
        (Pm, "9-12,12:30-13:30", (240, 0, 240)),
        (Pm, "9-14", (240, 0, 240)),
        // More than the half owed is overtime, less of it is missing.
        (Pm, "9-14/0", (240, 60, 240)),
        (Pm, "9-13:15/0", (240, 15, 240)),
        (Pm, "9-12:30/0", (210, 0, 270)),
        // The late lunch already took up the half hour worked at noon.
        (Pm, "9-12:30,13:30-13:45", (225, 0, 255)),
        (Am, "12-16/0", (240, 0, 240)),
        (Am, "12-17/0", (240, 60, 240)),
        (Am, "14-18", (240, 0, 240)),
    ] {
        let r = on_half(DayKind::Work, Some(&office()), value, Some(half));
        let missing = r.late_in + r.early_out + r.away;
        assert_eq!((r.regular, r.excess_open, missing), day, "{value}");
    }
    // What is made up is not the leave's to excuse: its own end of the day stays missing.
    let ends = |half, value| {
        let r = on_half(DayKind::Work, Some(&office()), value, Some(half));
        (r.late_in, r.early_out, r.away)
    };
    assert_eq!(ends(Pm, "9-13/0"), (0, 240, 0));
    // Work in the break makes up for the end of the half worked, never for coming late.
    assert_eq!(ends(Pm, "9:30-13:30/0"), (30, 240, 0));
    assert_eq!(ends(Pm, "9:30-14/0"), (30, 240, 0));
    assert_eq!(ends(Pm, "9:30-13/0"), (30, 240, 0));
    assert_eq!(ends(Am, "12-16/0"), (180, 60, 0));
    assert_eq!(ends(Am, "12-18/0"), (180, 0, 0));
    // A whole day worked, and no leave, read as before.
    let whole = on(DayKind::Work, Some(&office()), "9-13/0");
    assert_eq!((whole.regular, whole.excess_open), (180, 60));
}

#[test]
fn a_typed_break_counts_on_days_without_the_planned_one_too() {
    let none = Shift {
        breaks: vec![],
        ..office()
    };
    assert_eq!(read(&none, "9-18/60"), (480, 0, 60));
    let unscheduled = on(DayKind::NoSchedule, None, "9-18/30");
    assert_eq!(unscheduled.recognised, 510);
    let rest = on(DayKind::RestDay, None, "9-18/60");
    assert_eq!((rest.recognised, rest.excess_open), (480, 480));
    // Holiday work keeps the planned break unless the times say otherwise.
    for (value, minutes) in [("9-18", 480), ("9-18/30", 510), ("9-12,12:30-18", 510)] {
        let holiday = on(DayKind::WeeklyHoliday, Some(&office()), value);
        assert_eq!(holiday.recognised, minutes, "{value}");
    }
    // The planned break lies outside these hours.
    let late = on(DayKind::Work, Some(&office()), "14-20/60");
    assert_eq!((late.recognised, late.excess_open), (300, 60));
    // Holiday work is all of one kind: its break stays by the planned one.
    let holiday = on(DayKind::WeeklyHoliday, Some(&office()), "9-22/90").intervals;
    let spans: Vec<_> = holiday.iter().map(|i| (i.start, i.end)).collect();
    assert_eq!(spans, [(540, 720), (810, 1320)]);
}

#[test]
fn an_entry_saved_before_this_reading_counts_as_it_did() {
    let shift = office();
    let old = |spans: &[Window]| {
        let r = recognise_as_taken(
            (spans, None, None),
            Some(&shift),
            DayKind::Work,
            &[],
            &[],
            &[],
        );
        (r.recognised, r.excess_open, r.away)
    };
    // What 9-18/60 and 9-12,12:30-18 stored: 7:00, and the half hour not asked about.
    assert_eq!(old(&[w(540, 780), w(840, 1080)]), (420, 0, 60));
    assert_eq!(old(&[w(540, 720), w(750, 1080)]), (480, 0, 0));
}

/// Worked, night and undecided minutes of an evening day, read as an entry saved before this
/// reading and as the same value saved again.
fn saved_again(shift: &Shift, spans: &[Window], rest: Option<u16>) -> [(u32, u32, u32); 2] {
    let plan = DayPlan {
        kind: DayKind::Work,
        shift: Some(shift.clone()),
        ..DayPlan::unscheduled(None)
    };
    let read = |spans: &[Window], gap| {
        let r = recognise_as_taken(
            (spans, gap, None),
            Some(shift),
            DayKind::Work,
            &[],
            &[],
            &[],
        );
        let day = compute_planned_vs_actual(&plan, &r, &r.intervals);
        (day.actual_worked_minutes, day.night_minutes, r.excess_open)
    };
    // A typed length used to be stored as two spans around the middle of the day.
    let before = rest.map_or_else(|| spans.to_vec(), |rest| with_break(spans, rest));
    let gap = rest.unwrap_or_else(|| spans.windows(2).map(|p| p[1].start - p[0].end).sum());
    [read(&before, None), read(spans, Some(gap))]
}

#[test]
fn a_day_saved_again_never_loses_hours_but_a_long_evening_break_can_move_into_the_night() {
    let evening = |breaks: Vec<Window>| Shift {
        start: 840,
        end: 1380,
        breaks,
    };
    let shifts = [
        office(),
        night(),
        evening(vec![w(1230, 1290)]),
        evening(vec![w(960, 975), w(1230, 1290)]),
        evening(vec![]),
    ];
    let mut compared = 0;
    for shift in &shifts {
        for start in (shift.start - 60..shift.end - 60).step_by(75) {
            for end in (start + 60..=shift.end + 60).step_by(75) {
                let lengths = (15..end - start)
                    .step_by(75)
                    .map(|m| (vec![w(start, end)], Some(m)));
                let gaps = (start + 15..end - 45).step_by(75).flat_map(|from| {
                    [15, 30, 45].map(|m| (vec![w(start, from), w(from + m, end)], None))
                });
                for (spans, rest) in lengths.chain(gaps) {
                    let [before, after] = saved_again(shift, &spans, rest);
                    assert!(
                        after.0 >= before.0,
                        "{spans:?} {rest:?}: {before:?} {after:?}"
                    );
                    compared += 1;
                }
            }
        }
    }
    assert!(compared > 1_500, "{compared}");
    // 14-23/120 with a break at 20:30: it was 17:30-19:30, and is 20:30-22:30.
    let two_hours = saved_again(&shifts[2], &[w(840, 1380)], Some(120));
    assert_eq!(two_hours, [(360, 60, 0), (420, 30, 0)]);
    // 18-3/120 with a break at 22:00: as many hours, and half an hour less of them at night.
    let into_night = Shift {
        start: 1080,
        end: 1620,
        breaks: vec![w(1320, 1380)],
    };
    let same_hours = saved_again(&into_night, &[w(1080, 1620)], Some(120));
    assert_eq!(same_hours, [(420, 210, 0), (420, 180, 0)]);
}

/// A break written with the break word and its clock times is the same day as its times written
/// with a gap, whatever the plan: near the planned break it is that break, elsewhere it is one more.
#[test]
fn a_break_by_the_clock_counts_like_the_gap_it_leaves() {
    let read_both = |shift: &Shift, whole: &str, taken: &str, apart: &str| {
        let by_word = on(DayKind::Work, Some(shift), &with_break_word(whole, taken));
        assert_eq!(
            by_word,
            on(DayKind::Work, Some(shift), apart),
            "{whole} {taken} {apart}"
        );
        (by_word.recognised, by_word.away)
    };
    assert_eq!(
        read_both(&office(), "9-18", "15:00-15:30", "9-15,15:30-18"),
        (450, 30)
    );
    assert_eq!(
        read_both(&office(), "9-18", "12:30-13:30", "9-12:30,13:30-18"),
        (480, 0)
    );
    let clock = |m: u16| {
        let next_day = if m > 1440 { "+" } else { "" };
        format!("{}:{:02}{next_day}", (m % 1440) / 60, m % 60)
    };
    let start_clock = |m: u16| clock(m).trim_end_matches('+').to_owned();
    let mut compared = 0;
    for shift in [office(), night()] {
        for start in (shift.start - 60..=shift.start + 60).step_by(30) {
            for end in (shift.end - 90..=shift.end + 90).step_by(45) {
                for from in (start + 15..end - 90).step_by(30) {
                    for to in [from + 20, from + 60, from + 85] {
                        read_both(
                            &shift,
                            &format!("{}-{}", clock(start), clock(end)),
                            &format!("{}-{}", start_clock(from), start_clock(to)),
                            &format!(
                                "{}-{},{}-{}",
                                clock(start),
                                clock(from),
                                start_clock(to),
                                clock(end)
                            ),
                        );
                        compared += 1;
                    }
                }
            }
        }
    }
    assert!(compared > 2_000, "{compared}");
}

/// Days with several breaks: however one is written, its worked, night and undecided minutes
/// are the same.
#[test]
fn every_way_to_write_several_breaks_counts_the_same() {
    #[derive(serde::Deserialize)]
    struct Day {
        name: String,
        shift: String,
        breaks: Vec<String>,
        worked: u32,
        night: u32,
        open: u32,
        typed: Vec<String>,
    }
    #[derive(serde::Deserialize)]
    struct Days {
        days: Vec<Day>,
    }
    let fixture = include_str!("../../../../../../scripts/fixtures/attendance-break-days.json");
    let Days { days } = serde_json::from_str(fixture).unwrap();
    let minute = |clock: &str| -> u16 {
        let (h, m) = clock.split_once(':').unwrap();
        h.parse::<u16>().unwrap() * 60 + m.parse::<u16>().unwrap()
    };
    let window = |times: &str| {
        let (start, end) = times.split_once('-').unwrap();
        w(minute(start), minute(end))
    };
    for day in &days {
        let whole = window(&day.shift);
        let shift = Shift {
            start: whole.start,
            end: whole.end,
            breaks: day.breaks.iter().map(|b| window(b)).collect(),
        };
        let plan = DayPlan {
            kind: DayKind::Work,
            shift: Some(shift.clone()),
            ..DayPlan::unscheduled(None)
        };
        for value in &day.typed {
            let value = &value.replace('B', &words().break_mark[1]);
            let r = on(DayKind::Work, Some(&shift), value);
            let counted = compute_planned_vs_actual(&plan, &r, &r.intervals);
            assert_eq!(
                (
                    counted.actual_worked_minutes,
                    counted.night_minutes,
                    r.excess_open
                ),
                (day.worked, day.night, day.open),
                "{}: {value}",
                day.name
            );
        }
    }
}

#[test]
fn a_gap_as_far_from_two_breaks_stands_for_one_of_them() {
    let coffee = Shift {
        breaks: vec![w(600, 615), w(720, 780)],
        ..office()
    };
    // 45 minutes are nearer to an hour than to a quarter: the coffee break still comes off.
    assert_eq!(read(&coffee, "9-10:45,11:30-18"), (480, 15, 0));
    // A gap as short as the coffee break is that one.
    let early_lunch = Shift {
        breaks: vec![w(600, 615), w(690, 750)],
        ..office()
    };
    assert_eq!(read(&early_lunch, "9-10:45,11-18"), (465, 0, 0));
}

#[test]
fn a_break_taken_at_another_time_is_named() {
    let moved = |value: &str| {
        let (segments, gap) = typed_on(DayKind::Work, Some(&office()), value);
        moved_breaks(&segments, gap, Some(&office()))
            .iter()
            .map(|m| (m.planned, m.taken))
            .collect::<Vec<_>>()
    };
    let lunch = w(720, 780);
    assert_eq!(moved("9-10:30,11:30-18"), [(lunch, w(630, 690))]);
    assert_eq!(moved("9-12:20,13:20-18"), [(lunch, w(740, 800))]);
    // Within the planned break, without one, or too far to be one there is nothing to name.
    for value in [
        "9-12,13-18",
        "9-12:10,12:50-18",
        "9-18",
        "9-18/60",
        "9-15,16-18",
    ] {
        assert_eq!(moved(value), [], "{value}");
    }
}
