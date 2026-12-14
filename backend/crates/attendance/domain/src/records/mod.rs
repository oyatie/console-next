//! Attendance records (ATT S2): the entry grammar, the recognition rule and the marks
//! of a person-day. Pure: callers pass the plan, the entry and `today`.

mod grammar;
mod marks;
mod planned_vs_actual;
mod recognise;
mod recognition_interval;

pub use grammar::{Entry, ParseRefusal, parse};
pub use marks::{Mark, Recorded, Thresholds, Tone, marks};
pub use planned_vs_actual::{PlannedVsActual, compute_planned_vs_actual, night_work_mask};
pub use recognise::{
    IntervalCategory, IntervalReason, Minutes, RECOGNITION_RULE_VERSION, Recognition,
    RecognitionInterval, recognise, scheduled,
};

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

/// A stored entry's kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntryKind {
    Times,
    ClockInOnly,
    Absent,
    OutsideWork,
    BusinessTrip,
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
        }
    }
}

/// The entry a typed value stores: its kind and segments (minutes). The plan
/// decides what the grammar cannot: `22-07` on a shift that crosses midnight,
/// a shift code against the planned slot, the day-off mark ("hyu") against a planned workday.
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
) -> Result<(EntryKind, Vec<Window>), CellRefusal> {
    let shift = plan
        .shift
        .as_ref()
        .filter(|_| plan.kind == DayKind::Work || plan.holiday_work);
    let overnight = shift.is_some_and(|s| s.end > 1440);
    let record = |kind, segments| {
        if future {
            Err(CellRefusal::FutureDate)
        } else {
            Ok((kind, segments))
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
        )),
        None => Err(CellRefusal::NoShiftToCopy),
    };
    if raw.chars().take(41).count() > 40 {
        return Err(CellRefusal::Parse(ParseRefusal::Unreadable));
    }
    let value = grammar::normalise(raw);
    let parsed = grammar::parse_with_overnight(raw, long_span_minutes, confirmed, overnight);
    // Attendance words keep their meaning even when a tenant uses one as a slot code.
    if matches!(parsed, Ok(Entry::Shift(_)) | Err(ParseRefusal::Unreadable))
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
        Entry::OutsideWork => Ok((EntryKind::OutsideWork, vec![])),
        Entry::BusinessTrip => Ok((EntryKind::BusinessTrip, vec![])),
    }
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
    evaluate_with_decisions(plan, kind, segments, approved, &[], &[])
}

/// Evaluate only the portions of a decision covered by the current recorded entry.
#[must_use]
pub fn evaluate_with_decisions(
    plan: &DayPlan,
    kind: Option<EntryKind>,
    segments: &[Window],
    prior: &[Window],
    post: &[Window],
    not_work: &[Window],
) -> (Recorded, Recognition) {
    let regular_day = plan.kind == DayKind::Work;
    let shift = plan
        .shift
        .as_ref()
        .filter(|_| regular_day || plan.holiday_work);
    match kind {
        None | Some(EntryKind::Void) => (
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
            resolve_value("5-23", &plan(), true, 960, true),
            Err(CellRefusal::FutureDate)
        );
        assert_eq!(CellRefusal::FutureDate.code(), "future_date");
        assert_eq!(
            resolve_value("5-23", &plan(), false, 960, false)
                .unwrap_err()
                .code(),
            "span_too_long"
        );
        assert_eq!(
            resolve_value("5-23", &plan(), false, 960, true).unwrap().0,
            EntryKind::Times
        );
        assert_eq!(
            resolve_value("o", &plan(), true, 960, false).unwrap().0,
            EntryKind::OutsideWork
        );
        assert_eq!(
            resolve_value("출장", &plan(), true, 960, false).unwrap().0,
            EntryKind::BusinessTrip
        );
        assert_eq!(
            resolve_value("x", &plan(), false, 960, false).unwrap(),
            (EntryKind::Absent, vec![])
        );
        assert_eq!(
            resolve_value("7:52-", &plan(), false, 960, false).unwrap(),
            (
                EntryKind::ClockInOnly,
                vec![Window {
                    start: 472,
                    end: 473
                }]
            )
        );
        assert_eq!(
            resolve_value("=", &plan(), false, 960, false).unwrap(),
            (
                EntryKind::Times,
                vec![Window {
                    start: 540,
                    end: 1080
                }]
            )
        );
        let mut rest = plan();
        rest.kind = DayKind::RestDay;
        assert_eq!(
            resolve_value("=", &rest, false, 960, true),
            Err(CellRefusal::NoShiftToCopy)
        );
        assert_eq!(CellRefusal::NoShiftToCopy.code(), "no_shift_to_copy");
        rest.holiday_work = true;
        assert!(resolve_value("=", &rest, false, 960, true).is_ok());
        rest.shift = None;
        assert_eq!(
            resolve_value("=", &rest, false, 960, true),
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
        resolve_value(raw, plan, future, 960, false)
            .map_or_else(|r| r.code(), |(kind, _)| kind.as_str())
    }

    #[test]
    fn tenant_slot_codes_are_normalised_before_the_fallback_grammar() {
        for (code, raw) in [("A", " a "), ("G1", "Ｇ１"), ("오전", "오전"), ("Ä", "ä")] {
            let work = slot(code, DayKind::Work, Some((540, 1080)));
            assert_eq!(
                resolve_value(raw, &work, false, 960, false),
                Ok((
                    EntryKind::Times,
                    vec![Window {
                        start: 540,
                        end: 1080
                    }]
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
            resolve_value("22-07", &night, false, 960, false),
            Ok((EntryKind::Times, window(1320, 1860)))
        );
        assert_eq!(refusal("22-07", &day, false), "overnight_without_marker");
        assert_eq!(
            resolve_value("n", &night, false, 960, false),
            Ok((EntryKind::Times, window(1320, 1860)))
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
