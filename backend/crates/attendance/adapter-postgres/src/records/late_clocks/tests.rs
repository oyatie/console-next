// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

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
