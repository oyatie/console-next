// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_attendance_domain::records::evaluate_with_decisions;

fn plan(kind: DayKind, shift: Option<[u16; 4]>) -> DayPlan {
    let shift = shift.map(|[start, end, from, to]| Shift {
        start,
        end,
        breaks: vec![Window {
            start: from,
            end: to,
        }],
    });
    DayPlan {
        kind,
        holiday_work: shift.is_some() && kind != DayKind::Work,
        shift,
        slot_code: None,
        holiday_name: None,
    }
}

#[test]
fn money_may_be_due_past_the_schedule_and_for_night_and_holiday_minutes_inside_it() {
    let office = Some([540, 1080, 720, 780]);
    let evening = plan(DayKind::Work, Some([780, 1320, 1080, 1140]));
    let night = plan(DayKind::Work, Some([1320, 1860, 1560, 1620]));
    let holiday = plan(DayKind::PublicHoliday, office);
    let office = plan(DayKind::Work, office);
    let (off, unplanned) = (DayKind::WeeklyHoliday, DayKind::NoSchedule);
    let cases = [
        ("as planned", &office, 540, Some(1080), false),
        ("within the notice", &office, 535, Some(1085), false),
        ("past the notice", &office, 540, Some(1091), true),
        ("a night as planned", &night, 1320, Some(1860), true),
        (
            "minutes of the night, within the notice",
            &evening,
            780,
            Some(1325),
            false,
        ),
        ("a holiday as planned", &holiday, 540, Some(1080), true),
        ("a day off", &plan(off, None), 540, Some(1080), true),
        ("no schedule", &plan(unplanned, None), 540, Some(1080), true),
        ("no clock-out", &office, 540, None, true),
    ];
    for (name, plan, came, left, due) in cases {
        let clock = OwnClock {
            in_minutes: Some(came),
            out_minutes: left,
            ..OwnClock::default()
        };
        assert_eq!(owed(plan, &clock, 10), due, "{name}");
    }
}

#[test]
fn what_is_outside_the_schedule_is_what_the_recognition_of_the_day_says() {
    let shifts = [
        None,
        Some([540, 1080, 720, 780]),
        Some([1320, 1860, 1560, 1620]),
    ];
    let hours = [
        0, 539, 540, 720, 750, 780, 1080, 1090, 1400, 1600, 1860, 2100,
    ];
    let kinds = [
        DayKind::Work,
        DayKind::WeeklyHoliday,
        DayKind::PublicHoliday,
    ];
    for (kind, shift) in kinds.iter().flat_map(|k| shifts.map(|s| (*k, s))) {
        for holiday_work in [false, true] {
            let plan = DayPlan {
                holiday_work,
                ..plan(kind, shift)
            };
            for (start, end) in hours.iter().flat_map(|s| hours.map(|e| (*s, e))) {
                let worked = Window { start, end };
                let whole = evaluate_with_decisions(
                    &plan,
                    Some(EntryKind::Times),
                    &[worked],
                    (&[], &[], &[]),
                );
                assert_eq!(
                    outside_schedule(&plan, Minutes::window(worked)),
                    whole.1.outside_scheduled,
                    "{start} to {end} of {plan:?}"
                );
            }
        }
    }
}

/// What was clocked, what the record holds, and the minutes between.
type Outside<'a> = (&'a str, &'a [(u16, u16)], (u32, u32), u32);

#[test]
fn a_record_leaves_out_only_what_was_clocked_outside_it() {
    let nine_to_six = (540, 1080);
    let cases: [Outside; 6] = [
        ("within it", &[(540, 1080)], nine_to_six, 0),
        ("before and after", &[(510, 1260)], nine_to_six, 210),
        (
            "away between, then back",
            &[(540, 1260), (1290, 1320)],
            nine_to_six,
            210,
        ),
        (
            "away inside it",
            &[(540, 720), (780, 1140)],
            nine_to_six,
            60,
        ),
        ("only after it", &[(1100, 1160)], nine_to_six, 60),
        ("an absence", &[(780, 1080)], (0, 0), 300),
    ];
    for (name, stretches, held, minutes) in cases {
        let stored = StoredClock {
            clock: OwnClock {
                in_minutes: Some(stretches[0].0),
                out_minutes: stretches.last().map(|s| s.1),
                ..OwnClock::default()
            },
            stretches: stretches.to_vec(),
            stored_at: OffsetDateTime::UNIX_EPOCH,
        };
        assert_eq!(left_out(&stored, held), Some(minutes), "{name}");
    }
}
