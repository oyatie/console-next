// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
use crate::records::{IntervalReason, Recognition, recognise_as_taken, resolve_value};
use crate::schedule::{DayKind, DayPlan, Shift, Window};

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
    let plan = DayPlan {
        kind,
        shift: shift.cloned(),
        holiday_work: kind != DayKind::Work && shift.is_some(),
        ..DayPlan::unscheduled(None)
    };
    let read = resolve_value(value, &plan, false, 960, false, true);
    assert!(read.is_ok(), "{value}: {read:?}");
    let (_, segments, _, gap) = read.unwrap();
    recognise_as_taken((&segments, gap), shift, kind, &[], &[], &[])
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
    ] {
        assert_eq!(read(&office(), value), day, "{value}");
    }
}

#[test]
fn a_gap_that_touches_the_planned_break_is_the_break_as_taken() {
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
    // A gap replaces only the break it touches.
    assert_eq!(read(&three, "9-12,12:30-18"), (480, 30, 0));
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
    assert_eq!((late.recognised, late.excess_open), (300, 120));
}

#[test]
fn an_entry_saved_before_this_reading_counts_as_it_did() {
    let shift = office();
    let old = |spans: &[Window]| {
        let r = recognise_as_taken((spans, None), Some(&shift), DayKind::Work, &[], &[], &[]);
        (r.recognised, r.excess_open, r.away)
    };
    // What 9-18/60 and 9-12,12:30-18 stored: 7:00, and the half hour not asked about.
    assert_eq!(old(&[w(540, 780), w(840, 1080)]), (420, 0, 60));
    assert_eq!(old(&[w(540, 720), w(750, 1080)]), (480, 0, 0));
}
