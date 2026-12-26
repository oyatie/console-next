// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_attendance_domain::records::{Declared, evaluate_with_decisions};
use console_attendance_domain::schedule::Shift;
use time::Duration;
use uuid::Uuid;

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
                    outside_schedule(&plan, Minutes::window(worked)).count(),
                    whole.1.outside_scheduled,
                    "{start} to {end} of {plan:?}"
                );
            }
        }
    }
}

/// Minutes of the date: "9" or "18:05".
fn minute(text: &str) -> Option<u16> {
    let (hours, minutes) = text.split_once(':').unwrap_or((text, "0"));
    Some(hours.parse::<u16>().ok()? * 60 + minutes.parse::<u16>().ok()?)
}

fn pairs(text: &str) -> Vec<(Option<u16>, Option<u16>)> {
    let pairs = text.split(' ').filter_map(|pair| pair.split_once('-'));
    pairs.map(|(a, b)| (minute(a), minute(b))).collect()
}

/// "9-12 13-" is in at 9, out at 12, in again at 13 and never out.
fn clock(text: &str) -> StoredClock {
    let pairs = pairs(text);
    let stretches: Vec<_> = pairs.iter().filter_map(|&(a, b)| a.zip(b)).collect();
    let in_minutes = pairs.iter().find_map(|(came, _)| *came);
    let &(again, out_minutes) = pairs.last().unwrap();
    StoredClock {
        clock: OwnClock {
            in_minutes,
            out_minutes,
            again_minutes: again.filter(|at| out_minutes.is_none() && Some(*at) != in_minutes),
            ..OwnClock::default()
        },
        stretches,
        stored_at: OffsetDateTime::UNIX_EPOCH,
    }
}

/// "9-12 13-18" as clock times, "8h" as hours without them, "in" as a clock-in alone.
fn record(text: &str) -> Option<EntryRead> {
    let hours = text
        .strip_suffix('h')
        .and_then(|hours| hours.parse::<u16>().ok());
    let kind = match text {
        "" => return None,
        "in" => EntryKind::ClockInOnly,
        "elsewhere" => EntryKind::OutsideWork,
        "absent" => EntryKind::Absent,
        _ if hours.is_some() => EntryKind::Declared,
        _ => EntryKind::Times,
    };
    let segments = pairs(text).into_iter().filter_map(|(a, b)| a.zip(b));
    Some(EntryRead {
        id: Uuid::from_u128(1),
        batch_id: Uuid::nil(),
        kind,
        segments: segments.map(|(start, end)| Window { start, end }).collect(),
        declared: hours.map(|hours| Declared {
            work: [hours * 60, 0, 0, 0, 0, 0, 0, 0],
            ..Declared::default()
        }),
        break_minutes: None,
        source: String::new(),
        evidence_kind: String::new(),
        reason: None,
        supersedes_id: None,
        undone: false,
        created_at: OffsetDateTime::UNIX_EPOCH,
        created_by_name: String::new(),
    })
}

/// What a day `days` from today leaves out, and what waits for HR at a notice of `notice` minutes.
fn left(days: i64, plan: &DayPlan, held: &str, clocked: &str, notice: u32) -> Option<AfterClose> {
    let day = kst(OffsetDateTime::now_utc()).0 + Duration::days(days);
    let left = left_outside(day, &clock(clocked), record(held).as_ref(), plan, 960);
    left.map(|left| left.past(notice))
}

/// The record, the clock, and what they leave: whether pay may change, the minutes left out where
/// they are known, and the minutes short of the plan.
type Case<'a> = (&'a str, &'a str, Option<(bool, Option<u32>, Option<u32>)>);

/// Every kind of record beside every way to clock a day, with the rest inside the planned hours,
/// after them, before them, or apart from them.
#[test]
fn what_a_day_leaves_out_follows_from_its_stretches() {
    let office = plan(DayKind::Work, Some([540, 1080, 720, 780]));
    let late = plan(DayKind::Work, Some([840, 1320, 1080, 1140]));
    let night = plan(DayKind::Work, Some([1320, 1860, 1560, 1620]));
    let holiday = plan(DayKind::PublicHoliday, Some([540, 1080, 720, 780]));
    let off = plan(DayKind::WeeklyHoliday, None);
    let unplanned = plan(DayKind::NoSchedule, None);
    let nothing = Some((false, Some(0), None));
    let asked = |minutes| Some((true, Some(minutes), None));
    let listed = |minutes| Some((false, Some(minutes), None));
    let unknown = Some((true, None, None));
    let plans: [(&DayPlan, &[Case]); 6] = [
        (
            &office,
            &[
                ("", "9-18", nothing),
                ("", "8:55-18:05", listed(10)),
                ("", "9-18:11", asked(11)),
                ("", "8-18", listed(60)),
                ("", "9-12", Some((true, Some(0), Some(300)))),
                ("", "9-", unknown),
                ("", "8-12 13-", asked(60)),
                ("9-18", "9-18", None),
                ("9-18", "8:55-18", listed(5)),
                ("9-18", "9-19", asked(60)),
                ("9-18", "9-12 13-19", asked(60)),
                // Planned hours missing from the record are asked; only 08:00 to 09:00 came early.
                ("14-18", "9-18", asked(240)),
                ("14-18", "9-18:05", asked(245)),
                ("9-12 15-18", "9-18", asked(120)),
                ("9-18", "6-8 9-18", asked(120)),
                // Without the last clock-out the stretches before it count all the same.
                ("9-18", "6-8 9-", asked(120)),
                ("9-18", "9-", None),
                ("9-18", "9-18 18:05-", unknown),
                ("9-18", "-19", asked(60)),
                ("9-12 13-18", "9-12 -18", None),
                // Hours without clock times: only the totals are compared.
                ("8h", "9-18", None),
                ("8h", "8-17", None),
                ("8h", "8-18", listed(60)),
                ("8h", "9-19", asked(60)),
                ("8h", "9-", None),
                ("8h", "8-17 18-", unknown),
                ("elsewhere", "9-18", None),
                ("elsewhere", "9-20", asked(120)),
                ("absent", "13-18", asked(300)),
                ("in", "9-", None),
                ("in", "9-18", nothing),
            ],
        ),
        (
            &late,
            &[
                // Work that ended before the shift is work of its own, with a record or without.
                ("", "8-12 14-22", asked(240)),
                ("14-22", "8-12 14-22", asked(240)),
                ("14-22", "13-22", listed(60)),
            ],
        ),
        (&night, &[("", "22-31", Some((true, Some(0), None)))]),
        (
            &holiday,
            &[("", "9-18", asked(480)), ("9-18", "9-18", None)],
        ),
        (
            &off,
            &[("", "9-18", asked(540)), ("9-18", "7-18", asked(120))],
        ),
        (&unplanned, &[("", "9-18", asked(540))]),
    ];
    for (plan, cases) in plans {
        for (held, clocked, expected) in cases {
            let left = left(-2, plan, held, clocked, 10);
            let shown = left.map(|l| (l.owed, l.left_out_minutes, l.short_minutes));
            assert_eq!(shown, *expected, "{held:?} beside {clocked:?} of {plan:?}");
            let stands = !matches!(*held, "" | "in");
            assert!(left.is_none_or(|l| l.entry_id.is_some() == stands));
        }
    }
    // The company's number holds alike with a record and without.
    for held in ["", "9-18"] {
        let back = |notice| left(-2, &office, held, "9-18 19-19:30", notice).unwrap();
        assert_eq!((back(30).owed, back(29).owed), (false, true), "{held:?}");
        assert_eq!(back(30).left_out_minutes, Some(30));
    }
}

/// Whoever clocked out before the planned end may come back until then.
#[test]
fn a_day_is_short_only_once_its_planned_end_has_passed() {
    let office = plan(DayKind::Work, Some([540, 1080, 720, 780]));
    assert_eq!(left(1, &office, "", "9-12", 10), None);
    assert!(left(-1, &office, "", "9-12", 10).is_some());
}
