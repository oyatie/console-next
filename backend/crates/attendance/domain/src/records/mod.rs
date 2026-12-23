//! Attendance records (ATT S2): the entry grammar, the recognition rule and the marks
//! of a person-day. Pure: callers pass the plan, the entry and `today`.

mod declared;
mod grammar;
mod marks;
mod open_clock;
mod planned_vs_actual;
mod recognise;
mod recognition_interval;
mod weekly;
mod words;

pub use declared::{
    BUCKET_KEYS, Classified, DAY_MINUTES, Declared, HOLIDAY, NIGHT, OVERTIME,
    UNSCHEDULED_REGULAR_MINUTES, classify, declared_planned_vs_actual, evaluate_declared,
    holiday_kind, sum_flag,
};
pub use grammar::{Entry, Hours, ParseRefusal, parse};
pub use marks::{Mark, Recorded, Thresholds, Tone, marks};
pub use open_clock::{OpenClockIn, open_clock_in};
pub use planned_vs_actual::{PlannedVsActual, compute_planned_vs_actual, night_work_mask};
pub use recognise::{
    IntervalCategory, IntervalReason, Minutes, RECOGNITION_RULE_VERSION, Recognition,
    RecognitionInterval, recognise, scheduled,
};
pub use weekly::{RECOGNITION_RULE_V2, WEEKLY_REGULAR_MINUTES, reclassify_week};

use serde::{Deserialize, Serialize};

use crate::schedule::{DayKind, DayPlan, Window};

/// Why a person owes no attendance record on a day: they were off work by right.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OffWork {
    /// A whole day of approved annual leave.
    AnnualLeave,
    /// A day within an applied leave of absence.
    LeaveOfAbsence,
}

/// The half of a day's scheduled hours taken as approved leave.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HalfLeave {
    Am,
    Pm,
}

/// A stored entry's kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntryKind {
    Times,
    ClockInOnly,
    Absent,
    OutsideWork,
    BusinessTrip,
    /// Hours with no clock times (`8h`, `8h+2`).
    Declared,
    Void,
}

impl EntryKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Times => "TIMES",
            Self::ClockInOnly => "CLOCK_IN_ONLY",
            Self::Absent => "ABSENT",
            Self::OutsideWork => "OUTSIDE_WORK",
            Self::BusinessTrip => "BUSINESS_TRIP",
            Self::Declared => "DECLARED",
            Self::Void => "VOID",
        }
    }
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        [
            Self::Times,
            Self::ClockInOnly,
            Self::Absent,
            Self::OutsideWork,
            Self::BusinessTrip,
            Self::Declared,
            Self::Void,
        ]
        .into_iter()
        .find(|k| k.as_str() == raw)
    }
}

/// Why a cell cannot be saved beyond its grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellRefusal {
    Parse(ParseRefusal),
    /// `=` on a day with no shift to copy (holiday · rest day · no schedule).
    NoShiftToCopy,
    /// A record for a day that has not come yet (field work · business trip plans excepted).
    FutureDate,
    /// The Korean day-off mark ("hyu") on a planned workday, or a shift code other
    /// than the planned slot: only the work schedule changes the plan (input patterns I6).
    ScheduleChangeNeeded,
    /// The Korean day-off mark ("hyu"), or the day's own off slot, on a day the plan
    /// already has off.
    AlreadyDayOff,
    /// `-18`: read, but the store has no clock-out-only kind yet.
    ClockOutOnlyNotStored,
    /// The Korean annual-leave ("yeoncha") · half-day ("ban") marks …: read, but leave
    /// is not an attendance record and the leave
    /// domain is not in this build.
    LeaveNotStored,
    /// The Korean holiday word ("hyuil") on a day the plan has as a work day: the plan
    /// decides holiday work.
    DeclaredContradictsPlan,
}

impl CellRefusal {
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Parse(p) => p.code(),
            Self::NoShiftToCopy => "no_shift_to_copy",
            Self::FutureDate => "future_date",
            Self::ScheduleChangeNeeded => "schedule_change_needed",
            Self::AlreadyDayOff => "already_day_off",
            Self::ClockOutOnlyNotStored => "clock_out_only_not_stored",
            Self::LeaveNotStored => "leave_not_stored",
            Self::DeclaredContradictsPlan => "declared_contradicts_plan",
        }
    }
}

/// What a typed value stores: its kind, segments (minutes) and declared hours.
pub type Resolved = (EntryKind, Vec<Window>, Option<Declared>);

/// The entry a typed value stores. The plan decides what the grammar cannot: `22-07` on
/// a shift that crosses midnight, a shift code against the planned slot, the day-off mark
/// ("hyu") against a planned workday, `+2` on top of the planned shift, the holiday word
/// against a planned work day. `hours`: hours entry is released; without it hours are
/// refused as before.
///
/// # Errors
/// The grammar's refusal, `=` with nothing to copy, a future record, a value
/// that needs a work-schedule change, or a reading the store cannot hold yet.
pub fn resolve_value(
    raw: &str,
    plan: &DayPlan,
    future: bool,
    long_span_minutes: u32,
    confirmed: bool,
    hours: bool,
) -> Result<Resolved, CellRefusal> {
    let shift = plan
        .shift
        .as_ref()
        .filter(|_| plan.kind == DayKind::Work || plan.holiday_work);
    let overnight = shift.is_some_and(|s| s.end > 1440);
    let record = |kind, segments| {
        if future {
            Err(CellRefusal::FutureDate)
        } else {
            Ok((kind, segments, None))
        }
    };
    let as_scheduled = || match shift {
        _ if future => Err(CellRefusal::FutureDate),
        Some(s) => Ok((
            EntryKind::Times,
            vec![Window {
                start: s.start,
                end: s.end,
            }],
            None,
        )),
        None => Err(CellRefusal::NoShiftToCopy),
    };
    if raw.chars().take(41).count() > 40 {
        return Err(CellRefusal::Parse(ParseRefusal::Unreadable));
    }
    let value = grammar::normalise(raw);
    let read =
        |hours| grammar::parse_with_overnight(raw, long_span_minutes, confirmed, overnight, hours);
    let parsed = read(hours);
    // Attendance words keep their meaning even when a tenant uses one as a slot code, and
    // the code is read before hours are: a tenant's 8H is its shift, as it always was.
    let before = read(false);
    if (matches!(before, Ok(Entry::Shift(_)) | Err(ParseRefusal::Unreadable))
        || (hours && before == Err(ParseRefusal::HoursWithoutTimes)))
        && plan
            .slot_code
            .as_deref()
            .is_some_and(|code| grammar::normalise(code).to_lowercase() == value.to_lowercase())
    {
        return if shift.is_some() {
            as_scheduled()
        } else {
            Err(CellRefusal::AlreadyDayOff)
        };
    }
    let entry = parsed.map_err(|refusal| {
        if refusal == ParseRefusal::Unreadable
            && plan.slot_code.is_some()
            && value.chars().all(char::is_alphanumeric)
            && value.chars().any(char::is_alphabetic)
        {
            CellRefusal::ScheduleChangeNeeded
        } else {
            CellRefusal::Parse(refusal)
        }
    })?;
    match entry {
        Entry::Times(spans) => record(EntryKind::Times, spans),
        Entry::ClockInOnly(start) => record(
            EntryKind::ClockInOnly,
            vec![Window {
                start,
                end: start + 1,
            }],
        ),
        Entry::AsScheduled => as_scheduled(),
        Entry::Shift(_) => Err(CellRefusal::ScheduleChangeNeeded),
        Entry::DayOff if shift.is_some() || plan.kind == DayKind::NoSchedule => {
            Err(CellRefusal::ScheduleChangeNeeded)
        }
        Entry::DayOff => Err(CellRefusal::AlreadyDayOff),
        Entry::ClockOutOnly(_) => Err(CellRefusal::ClockOutOnlyNotStored),
        Entry::Leave(_) => Err(CellRefusal::LeaveNotStored),
        Entry::Absent => record(EntryKind::Absent, vec![]),
        Entry::OutsideWork => Ok((EntryKind::OutsideWork, vec![], None)),
        Entry::BusinessTrip => Ok((EntryKind::BusinessTrip, vec![], None)),
        Entry::Hours(_) if future => Err(CellRefusal::FutureDate),
        Entry::Hours(h) => {
            let work = match (h.work, shift) {
                (Some(work), _) => work,
                (None, Some(s)) => s.minutes(),
                (None, None) => return Err(CellRefusal::NoShiftToCopy),
            };
            if u32::from(work) + u32::from(h.overtime) > DAY_MINUTES {
                return Err(CellRefusal::Parse(ParseRefusal::HoursOverDay));
            }
            if h.night > work + h.overtime {
                return Err(CellRefusal::Parse(ParseRefusal::NightExceedsHours));
            }
            resolve_hours(plan, false, Declared::of(h, work))
        }
    }
}

/// Clock times with a break of `minutes` taken in the middle of their longest span, as the
/// grammar places a break typed with the times. Unchanged when no span is long enough.
#[must_use]
pub fn with_break(segments: &[Window], minutes: u16) -> Vec<Window> {
    let longest = segments
        .iter()
        .enumerate()
        .max_by_key(|(i, w)| (w.end - w.start, std::cmp::Reverse(*i)));
    match longest {
        Some((i, w)) if minutes > 0 && w.end - w.start > minutes => {
            let mid = w.start + (w.end - w.start - minutes) / 2;
            let mut out = segments.to_vec();
            out.splice(
                i..=i,
                [
                    Window {
                        start: w.start,
                        end: mid,
                    },
                    Window {
                        start: mid + minutes,
                        end: w.end,
                    },
                ],
            );
            out
        }
        _ => segments.to_vec(),
    }
}

/// The entry hours entered by field store. A planned work day refuses holiday work.
///
/// # Errors
/// A future record, holiday work on a planned work day, more than a day or no hours.
pub fn resolve_hours(plan: &DayPlan, future: bool, d: Declared) -> Result<Resolved, CellRefusal> {
    if future {
        return Err(CellRefusal::FutureDate);
    }
    if plan.kind == DayKind::Work
        && d.work
            .iter()
            .enumerate()
            .any(|(i, m)| i & HOLIDAY != 0 && *m > 0)
    {
        return Err(CellRefusal::DeclaredContradictsPlan);
    }
    if d.total() > DAY_MINUTES {
        return Err(CellRefusal::Parse(ParseRefusal::HoursOverDay));
    }
    if !d.is_valid() {
        return Err(CellRefusal::Parse(ParseRefusal::Unreadable));
    }
    Ok((EntryKind::Declared, vec![], Some(d)))
}

/// Recognition of a stored entry on its planned day. Field work · business trip count
/// as the contractual hours (Labor Standards Act §58①); absence and nothing recognise
/// nothing. Holiday
/// work retains the shift breaks, but has no regular scheduled minutes.
#[must_use]
pub fn evaluate(
    plan: &DayPlan,
    kind: Option<EntryKind>,
    segments: &[Window],
    approved: &[Window],
) -> (Recorded, Recognition) {
    evaluate_with_decisions(plan, kind, segments, (approved, &[], &[]))
}

/// Evaluate only the portions of a decision covered by the current recorded entry.
/// Declared hours carry no segments: `evaluate_declared` reads them, here they record
/// nothing.
#[must_use]
pub fn evaluate_with_decisions(
    plan: &DayPlan,
    kind: Option<EntryKind>,
    segments: &[Window],
    (prior, post, not_work): (&[Window], &[Window], &[Window]),
) -> (Recorded, Recognition) {
    let regular_day = plan.kind == DayKind::Work;
    let shift = plan
        .shift
        .as_ref()
        .filter(|_| regular_day || plan.holiday_work);
    match kind {
        None | Some(EntryKind::Void | EntryKind::Declared) => (
            Recorded::Nothing,
            recognise(&[], shift, plan.kind, prior, post, not_work),
        ),
        Some(EntryKind::Absent) => (
            Recorded::Absent,
            recognise(&[], shift, plan.kind, prior, post, not_work),
        ),
        Some(EntryKind::ClockInOnly) => (Recorded::ClockInOnly, Recognition::default()),
        Some(EntryKind::OutsideWork | EntryKind::BusinessTrip) => {
            let span = shift
                .map(|s| {
                    vec![Window {
                        start: s.start,
                        end: s.end,
                    }]
                })
                .unwrap_or_default();
            (
                Recorded::Away,
                recognise(&span, shift, plan.kind, prior, post, not_work),
            )
        }
        Some(EntryKind::Times) => (
            Recorded::Times,
            recognise(segments, shift, plan.kind, prior, post, not_work),
        ),
    }
}

#[cfg(test)]
mod value_tests {
    use super::*;
    use crate::schedule::{DayKind, Shift};

    fn plan() -> DayPlan {
        DayPlan {
            kind: DayKind::Work,
            shift: Some(Shift {
                start: 540,
                end: 1080,
                breaks: vec![],
            }),
            slot_code: None,
            holiday_name: None,
            holiday_work: false,
        }
    }

    #[test]
    fn digits_only_unreadable_on_a_slotted_day_is_not_a_schedule_change() {
        let work = slot("A", DayKind::Work, Some((540, 1080)));
        assert_eq!(refusal("999", &work, false), "entry_unreadable");
        assert_eq!(refusal("999A", &work, false), "schedule_change_needed");
    }

    #[test]
    fn a_shift_ending_at_midnight_does_not_imply_a_next_day_end() {
        let midnight = slot("M", DayKind::Work, Some((960, 1440)));
        assert_eq!(
            refusal("22-06", &midnight, false),
            "overnight_without_marker"
        );
        assert_eq!(refusal("22-06+", &midnight, false), "TIMES");
        let overnight = slot("M", DayKind::Work, Some((960, 1441)));
        assert_eq!(refusal("22-06", &overnight, false), "TIMES");
    }

    #[test]
    fn confirmation_never_bypasses_future_date_or_missing_schedule_guards() {
        assert_eq!(
            resolve_value("5-23", &plan(), true, 960, true, true),
            Err(CellRefusal::FutureDate)
        );
        assert_eq!(CellRefusal::FutureDate.code(), "future_date");
        assert_eq!(
            resolve_value("5-23", &plan(), false, 960, false, true)
                .unwrap_err()
                .code(),
            "span_too_long"
        );
        assert_eq!(
            resolve_value("5-23", &plan(), false, 960, true, true)
                .unwrap()
                .0,
            EntryKind::Times
        );
        assert_eq!(
            resolve_value("o", &plan(), true, 960, false, true)
                .unwrap()
                .0,
            EntryKind::OutsideWork
        );
        assert_eq!(
            resolve_value("출장", &plan(), true, 960, false, true)
                .unwrap()
                .0,
            EntryKind::BusinessTrip
        );
        assert_eq!(
            resolve_value("x", &plan(), false, 960, false, true).unwrap(),
            (EntryKind::Absent, vec![], None)
        );
        assert_eq!(
            resolve_value("7:52-", &plan(), false, 960, false, true).unwrap(),
            (
                EntryKind::ClockInOnly,
                vec![Window {
                    start: 472,
                    end: 473
                }],
                None
            )
        );
        assert_eq!(
            resolve_value("=", &plan(), false, 960, false, true).unwrap(),
            (
                EntryKind::Times,
                vec![Window {
                    start: 540,
                    end: 1080
                }],
                None
            )
        );
        let mut rest = plan();
        rest.kind = DayKind::RestDay;
        assert_eq!(
            resolve_value("=", &rest, false, 960, true, true),
            Err(CellRefusal::NoShiftToCopy)
        );
        assert_eq!(CellRefusal::NoShiftToCopy.code(), "no_shift_to_copy");
        rest.holiday_work = true;
        assert!(resolve_value("=", &rest, false, 960, true, true).is_ok());
        rest.shift = None;
        assert_eq!(
            resolve_value("=", &rest, false, 960, true, true),
            Err(CellRefusal::NoShiftToCopy)
        );
    }

    fn slot(code: &str, kind: DayKind, shift: Option<(u16, u16)>) -> DayPlan {
        DayPlan {
            kind,
            shift: shift.map(|(start, end)| Shift {
                start,
                end,
                breaks: vec![],
            }),
            slot_code: Some(code.to_owned()),
            holiday_name: None,
            holiday_work: false,
        }
    }

    fn refusal(raw: &str, plan: &DayPlan, future: bool) -> &'static str {
        resolve_value(raw, plan, future, 960, false, true)
            .map_or_else(|r| r.code(), |(kind, _, _)| kind.as_str())
    }

    #[test]
    fn tenant_slot_codes_are_normalised_before_the_fallback_grammar() {
        for (code, raw) in [("A", " a "), ("G1", "Ｇ１"), ("오전", "오전"), ("Ä", "ä")] {
            let work = slot(code, DayKind::Work, Some((540, 1080)));
            assert_eq!(
                resolve_value(raw, &work, false, 960, false, true),
                Ok((
                    EntryKind::Times,
                    vec![Window {
                        start: 540,
                        end: 1080
                    }],
                    None
                ))
            );
            assert_eq!(refusal(raw, &work, true), "future_date");
            let off = slot(code, DayKind::RestDay, None);
            assert_eq!(refusal(raw, &off, false), "already_day_off");
        }
        let other = slot("G1", DayKind::Work, Some((540, 1080)));
        assert_eq!(refusal("A", &other, false), "schedule_change_needed");
        assert_eq!(refusal("A", &plan(), false), "entry_unreadable");
        assert_eq!(refusal("9-1x", &other, false), "entry_unreadable");
    }

    #[test]
    fn a_slot_code_shaped_like_hours_is_the_tenant_shift_with_hours_entry_on_or_off() {
        let nine_to_six = Ok((
            EntryKind::Times,
            vec![Window {
                start: 540,
                end: 1080,
            }],
            None,
        ));
        for code in ["8H", "12H", "8h", "4h"] {
            let work = slot(code, DayKind::Work, Some((540, 1080)));
            for hours in [false, true] {
                assert_eq!(
                    resolve_value(code, &work, false, 960, false, hours),
                    nine_to_six,
                    "{code} hours {hours}"
                );
            }
            // A day with no shift still says the day is off, as before.
            let off = slot(code, DayKind::RestDay, None);
            assert_eq!(refusal(code, &off, false), "already_day_off");
        }
        // A digits-only code was refused as hours without times before release, and still is.
        let twelve = slot("12", DayKind::Work, Some((540, 1080)));
        let before = resolve_value("12", &twelve, false, 960, false, false);
        assert_eq!(before.map_err(|r| r.code()), Err("hours_without_times"));
        assert_eq!(
            resolve_value("12", &twelve, false, 960, false, true),
            nine_to_six,
            "released, the tenant's code wins over twelve hours"
        );
        // Hours that are not the planned code are still hours.
        let eight = slot("8H", DayKind::Work, Some((540, 1080)));
        assert!(matches!(
            resolve_value("9h", &eight, false, 960, false, true),
            Ok((EntryKind::Declared, _, Some(_)))
        ));
    }

    #[test]
    fn reserved_attendance_words_win_over_colliding_tenant_slots() {
        for (code, raw, expected) in [
            ("X", "ｘ", "ABSENT"),
            ("결", "결", "ABSENT"),
            ("결근", "결근", "ABSENT"),
            ("O", "o", "OUTSIDE_WORK"),
            ("외", "외", "OUTSIDE_WORK"),
            ("외근", "외근", "OUTSIDE_WORK"),
            ("출장", "출장", "BUSINESS_TRIP"),
            ("휴", "휴", "schedule_change_needed"),
            ("연차", "연차", "leave_not_stored"),
            ("재택", "재택", "activity_not_stored"),
            ("지각", "지각", "status_is_derived"),
            ("출", "출", "code_ambiguous"),
        ] {
            let work = slot(code, DayKind::Work, Some((540, 1080)));
            assert_eq!(refusal(raw, &work, false), expected, "{code}: {raw}");
        }
        let off = slot("O", DayKind::RestDay, None);
        assert_eq!(refusal("o", &off, false), "OUTSIDE_WORK");
        let work = slot("X", DayKind::Work, Some((540, 1080)));
        assert_eq!(refusal("x", &work, true), "future_date");
    }

    #[test]
    fn activity_words_never_store_an_untagged_entry() {
        for raw in ["재", "재택", "교육", "재택 9-18", "교육 9-18", "재택 7:52-"] {
            assert_eq!(refusal(raw, &plan(), false), "activity_not_stored", "{raw}");
        }
    }

    #[test]
    fn the_plan_reads_night_ends_shift_codes_and_days_off() {
        let night = slot("N", DayKind::Work, Some((1320, 1860)));
        let day = plan();
        let off = slot("비", DayKind::RestDay, None);
        let window = |start, end| vec![Window { start, end }];
        assert_eq!(
            resolve_value("22-07", &night, false, 960, false, true),
            Ok((EntryKind::Times, window(1320, 1860), None))
        );
        assert_eq!(refusal("22-07", &day, false), "overnight_without_marker");
        assert_eq!(
            resolve_value("n", &night, false, 960, false, true),
            Ok((EntryKind::Times, window(1320, 1860), None))
        );
        assert_eq!(refusal("N", &night, true), "future_date");
        assert_eq!(refusal("D", &night, false), "schedule_change_needed");
        assert_eq!(refusal("D", &day, false), "schedule_change_needed");
        assert_eq!(refusal("비", &off, false), "already_day_off");
        assert_eq!(refusal("휴", &night, false), "schedule_change_needed");
        assert_eq!(refusal("OFF", &off, false), "already_day_off");
        let unscheduled = DayPlan::unscheduled(None);
        assert_eq!(
            refusal("휴무", &unscheduled, false),
            "schedule_change_needed"
        );
        assert_eq!(refusal("D", &unscheduled, false), "schedule_change_needed");
        for raw in ["연차", "반", "v", "병가"] {
            assert_eq!(refusal(raw, &day, false), "leave_not_stored", "{raw}");
            assert_eq!(refusal(raw, &day, true), "leave_not_stored", "{raw}");
        }
        assert_eq!(refusal("-18", &day, false), "clock_out_only_not_stored");
        assert_eq!(refusal("9–18", &day, false), "TIMES");
        assert_eq!(refusal("결", &day, true), "future_date");
        assert_eq!(refusal("외", &day, true), "OUTSIDE_WORK");
        assert_eq!(refusal("재택", &day, false), "activity_not_stored");
        assert_eq!(refusal("지각", &day, false), "status_is_derived");
    }

    #[test]
    fn hours_resolve_against_the_plan_without_inventing_clock_times() {
        let day = plan();
        let declared =
            |raw: &str, plan: &DayPlan| resolve_value(raw, plan, false, 960, false, true);
        // The entered minutes as the old fields read: work, overtime, holiday, night.
        let hours = |work: u16, overtime: u16, holiday: u16, night: u16| {
            let typed = Hours {
                work: Some(work.max(holiday)),
                overtime,
                holiday: holiday > 0,
                night,
            };
            Declared::of(typed, work.max(holiday))
        };
        assert_eq!(
            declared("8h+2", &day),
            Ok((EntryKind::Declared, vec![], Some(hours(480, 120, 0, 0))))
        );
        // `+2` alone is the planned shift's work minutes plus the overtime.
        assert_eq!(declared("+2", &day).unwrap().2, Some(hours(540, 120, 0, 0)));
        let mut lunch = plan();
        lunch.shift.as_mut().unwrap().breaks = vec![Window {
            start: 720,
            end: 780,
        }];
        assert_eq!(
            declared("+2", &lunch).unwrap().2,
            Some(hours(480, 120, 0, 0))
        );
        assert_eq!(
            refusal("+2", &DayPlan::unscheduled(None), false),
            "no_shift_to_copy"
        );
        // The Korean holiday and night words, from the grammar's word list.
        let w = super::words::words();
        let (holiday, night_word) = (&w.holiday[1], &w.night[0]);
        let off = slot("R", DayKind::RestDay, None);
        assert_eq!(refusal("+2", &off, false), "no_shift_to_copy");
        assert_eq!(
            declared(&format!("8 {holiday}"), &off).unwrap().2,
            Some(hours(0, 0, 480, 0))
        );
        assert_eq!(declared("8", &off).unwrap().2, Some(hours(480, 0, 0, 0)));
        assert_eq!(
            refusal(&format!("8 {holiday}"), &day, false),
            "declared_contradicts_plan"
        );
        assert_eq!(
            CellRefusal::DeclaredContradictsPlan.code(),
            "declared_contradicts_plan"
        );
        assert_eq!(refusal("8h", &day, true), "future_date");
        let none = DayPlan::unscheduled(None);
        assert_eq!(
            declared(&format!("10h {night_word} 2h"), &none).unwrap().2,
            Some(hours(600, 0, 0, 120))
        );
        let mut long = plan();
        long.shift = Some(Shift {
            start: 0,
            end: 1380,
            breaks: vec![],
        });
        assert_eq!(refusal("+2", &long, false), "hours_over_day");
        let night = slot("N", DayKind::Work, Some((1320, 1860)));
        assert_eq!(
            declared(&format!("+1 {night_word} 9"), &night).unwrap().2,
            Some(hours(540, 60, 0, 540))
        );
        assert_eq!(
            refusal(&format!("+1 {night_word} 11"), &night, false),
            "night_exceeds_hours"
        );
    }

    #[test]
    fn before_hours_are_released_the_cell_refuses_them_as_it_did() {
        let day = plan();
        for (raw, code) in [
            ("8", "hours_without_times"),
            ("+2", "overtime_typed"),
            // The grammar did not know the hour mark before release.
            ("8h", "entry_unreadable"),
        ] {
            assert_eq!(
                resolve_value(raw, &day, false, 960, false, false)
                    .unwrap_err()
                    .code(),
                code,
                "{raw}"
            );
        }
        assert!(resolve_value("9-18", &day, false, 960, false, false).is_ok());
    }
}

#[cfg(test)]
mod kind_tests {
    use super::*;

    #[test]
    fn stored_entry_kinds_round_trip_and_refuse_unknown_codes() {
        for (kind, code) in [
            (EntryKind::Times, "TIMES"),
            (EntryKind::ClockInOnly, "CLOCK_IN_ONLY"),
            (EntryKind::Absent, "ABSENT"),
            (EntryKind::OutsideWork, "OUTSIDE_WORK"),
            (EntryKind::BusinessTrip, "BUSINESS_TRIP"),
            (EntryKind::Declared, "DECLARED"),
            (EntryKind::Void, "VOID"),
        ] {
            assert_eq!(kind.as_str(), code);
            assert_eq!(EntryKind::parse(code), Some(kind));
            assert_eq!(EntryKind::parse(&code.to_lowercase()), None);
        }
        assert_eq!(EntryKind::parse(""), None);
        assert_eq!(EntryKind::parse("UNKNOWN"), None);
    }

    #[test]
    fn evaluating_raw_evidence_requires_a_work_plan_for_scheduled_recognition() {
        let mut plan = DayPlan {
            kind: DayKind::Work,
            shift: Some(crate::schedule::Shift {
                start: 540,
                end: 1080,
                breaks: vec![],
            }),
            slot_code: None,
            holiday_name: None,
            holiday_work: false,
        };
        let span = [Window {
            start: 540,
            end: 1080,
        }];
        let (recorded, rec) = evaluate(&plan, Some(EntryKind::Times), &span, &[]);
        assert_eq!(recorded, Recorded::Times);
        assert_eq!(rec.recognised, 540);
        for kind in [
            None,
            Some(EntryKind::Void),
            Some(EntryKind::Declared),
            Some(EntryKind::Absent),
            Some(EntryKind::ClockInOnly),
        ] {
            assert_eq!(evaluate(&plan, kind, &span, &[]).1.recognised, 0);
        }
        for kind in [EntryKind::OutsideWork, EntryKind::BusinessTrip] {
            assert_eq!(evaluate(&plan, Some(kind), &[], &[]).1.recognised, 540);
        }
        plan.kind = DayKind::RestDay;
        assert_eq!(
            evaluate(&plan, Some(EntryKind::Times), &span, &[])
                .1
                .recognised,
            540
        );
        assert_eq!(
            evaluate(&plan, Some(EntryKind::OutsideWork), &[], &[])
                .1
                .recognised,
            0
        );
    }
}
