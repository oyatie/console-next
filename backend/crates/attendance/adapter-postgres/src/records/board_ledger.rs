// SPDX-License-Identifier: LicenseRef-Proprietary
//! Where the day board puts a person-day: its part of the partition ledger, and whether its group counts it.

use console_attendance_application::records_read::{DayRead, Ledger};
use console_attendance_domain::records::{EntryKind, at_work};
use console_attendance_domain::schedule::DayKind;

use super::day::owes_schedule;

/// Where `classify` put a person-day, for the group lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Counted {
    /// On a leave of absence with nothing recorded: not an attendance subject that day, counted in `on_leave` alone.
    OnLeave,
    /// A day off, counted in `rest`.
    DayOff,
    /// No schedule and nothing recorded, counted in `no_schedule`.
    Unscheduled,
    /// Not over yet for this person, both counted in `pending`: neither normal nor missing.
    ClockedIn,
    Waiting,
    /// In any other part.
    Subject,
}

/// Puts the person-day in its part of the ledger.
pub(super) fn classify(l: &mut Ledger, d: &DayRead) -> Counted {
    let work = d.plan.kind == DayKind::Work || d.plan.holiday_work;
    let kind = d
        .entry
        .as_ref()
        .map(|e| e.kind)
        .filter(|k| *k != EntryKind::Void);
    let slot = match (d.plan.kind, kind) {
        // A person on a leave of absence with nothing recorded owes neither a record nor a schedule, by the same rule
        // the marks, the close and the schedule tree follow.
        _ if !owes_schedule(d.off_work, d.entry.as_ref()) => {
            l.on_leave += 1;
            return Counted::OnLeave;
        }
        (DayKind::NoSchedule, None) => {
            l.no_schedule += 1;
            l.people += 1;
            return Counted::Unscheduled;
        }
        (DayKind::NoSchedule, _) => &mut l.no_schedule,
        // A day of annual leave owes nothing, so it is counted with the days off.
        (_, None) if !work || d.off_work.is_some() => {
            l.rest += 1;
            l.people += 1;
            return Counted::DayOff;
        }
        // The mark says whether a record is owed: not before the day has ended, nor before the company started.
        (_, None) if d.marks.is_empty() => {
            l.pending += 1;
            l.people += 1;
            return Counted::Waiting;
        }
        (_, None) => &mut l.no_record,
        // On any date: a night shift is under way after its day has ended.
        _ if at_work(kind, &d.marks) => {
            l.pending += 1;
            l.clocked_in += 1;
            l.people += 1;
            return Counted::ClockedIn;
        }
        (_, Some(EntryKind::ClockInOnly)) => &mut l.missing_out,
        (_, Some(EntryKind::Absent)) => &mut l.absent,
        (_, Some(EntryKind::OutsideWork)) => &mut l.outside,
        (_, Some(EntryKind::BusinessTrip)) => &mut l.trip,
        _ if d.recognition.late_in + d.recognition.early_out + d.recognition.away > 0 => {
            &mut l.late_or_early
        }
        _ => &mut l.normal,
    };
    *slot += 1;
    l.people += 1;
    Counted::Subject
}

#[cfg(test)]
mod tests {
    use console_attendance_application::records_read::{EntryRead, PlanRead, RecognitionRead};
    use console_attendance_domain::records::{Mark, OffWork};
    use time::OffsetDateTime;
    use time::macros::date;

    use super::*;
    use console_attendance_domain::records::EntryKind;
    use uuid::Uuid;

    fn day(entry: Option<EntryKind>, off_work: Option<OffWork>) -> DayRead {
        DayRead {
            date: date!(2026 - 10 - 13),
            plan: PlanRead {
                kind: DayKind::Work,
                shift: None,
                holiday_name: None,
                holiday_work: false,
            },
            entry: entry.map(|kind| EntryRead {
                id: Uuid::nil(),
                batch_id: Uuid::nil(),
                kind,
                segments: Vec::new(),
                declared: None,
                break_minutes: None,
                source: "MANUAL".into(),
                evidence_kind: "PAPER_SHEET".into(),
                reason: None,
                supersedes_id: None,
                undone: false,
                created_at: OffsetDateTime::UNIX_EPOCH,
                created_by_name: String::new(),
            }),
            recognition: RecognitionRead::default(),
            intervals: Vec::new(),
            marks: Vec::new(),
            planned_vs_actual: None,
            off_work,
            half_leave: Vec::new(),
            clock: None,
            clock_difference: None,
            kept: None,
            month_state: None,
            week_elsewhere_minutes: None,
        }
    }

    /// The day as the board has it: `judged` marks the record or the clock-out it owes.
    fn ledger(judged: bool, d: &DayRead) -> (Ledger, Counted) {
        let mut l = Ledger::default();
        let mut d = d.clone();
        let kind = d.entry.as_ref().map(|e| e.kind);
        d.marks = match kind {
            None if d.off_work.is_none() => vec![Mark::NoRecord],
            Some(EntryKind::ClockInOnly) => vec![Mark::MissingOut],
            _ => Vec::new(),
        };
        d.marks.retain(|_| judged);
        let counted = classify(&mut l, &d);
        (l, counted)
    }

    #[test]
    fn a_day_of_annual_leave_counts_as_a_day_off_on_the_ledger() {
        // Nothing is pending on a day nobody owes a record for, even before it ends.
        for judged in [true, false] {
            let (l, counted) = ledger(judged, &day(None, Some(OffWork::AnnualLeave)));
            assert_eq!(counted, Counted::DayOff);
            assert_eq!(
                (l.rest, l.no_record, l.pending, l.people, l.on_leave),
                (1, 0, 0, 1, 0),
                "judged={judged}"
            );
        }
        let (l, counted) = ledger(true, &day(None, None));
        assert_eq!(
            (l.rest, l.no_record, counted),
            (0, 1, Counted::Subject),
            "an unrecorded work day stays a gap"
        );
    }

    #[test]
    fn a_day_that_owes_nothing_yet_is_neither_a_gap_nor_normal() {
        for (entry, gap, part) in [
            (None, (1, 0), Counted::Waiting),
            (Some(EntryKind::ClockInOnly), (0, 1), Counted::ClockedIn),
        ] {
            let counts = |judged| {
                let (l, counted) = ledger(judged, &day(entry, None));
                let gaps = (l.no_record, l.missing_out);
                let open = (l.pending, l.clocked_in);
                (open, gaps, l.normal, l.people, counted)
            };
            let clocked_in = i64::from(entry.is_some());
            assert_eq!(counts(false), ((1, clocked_in), (0, 0), 0, 1, part));
            assert_eq!(counts(true), ((0, 0), gap, 0, 1, Counted::Subject));
        }
    }

    #[test]
    fn a_day_that_is_not_over_counts_who_is_at_work_and_who_has_nothing_recorded_yet() {
        let (l, counted) = ledger(false, &day(None, None));
        assert_eq!((l.people, l.pending, l.clocked_in), (1, 1, 0));
        assert_eq!(counted, Counted::Waiting);
        // Also on a day off, and until the clock-out is missed.
        for kind in [DayKind::Work, DayKind::RestDay] {
            let mut d = day(Some(EntryKind::ClockInOnly), None);
            d.plan.kind = kind;
            let (l, counted) = ledger(false, &d);
            assert_eq!((l.people, l.pending, l.clocked_in), (1, 1, 1), "{kind:?}");
            assert_eq!(counted, Counted::ClockedIn);
            let (l, counted) = ledger(true, &d);
            assert_eq!(
                (l.pending, l.missing_out, counted),
                (0, 1, Counted::Subject)
            );
        }
    }

    #[test]
    fn a_person_on_a_leave_of_absence_is_left_out_of_the_head_count() {
        for judged in [true, false] {
            let (l, counted) = ledger(judged, &day(None, Some(OffWork::LeaveOfAbsence)));
            assert_eq!(counted, Counted::OnLeave);
            assert_eq!(
                (l.people, l.rest, l.no_record, l.pending, l.on_leave),
                (0, 0, 0, 0, 1),
                "judged={judged}"
            );
        }
        // A person on a leave of absence owes no schedule either.
        let mut unscheduled = day(None, Some(OffWork::LeaveOfAbsence));
        unscheduled.plan.kind = DayKind::NoSchedule;
        let (l, counted) = ledger(true, &unscheduled);
        assert_eq!(counted, Counted::OnLeave);
        assert_eq!((l.people, l.no_schedule, l.on_leave), (0, 0, 1));
    }

    #[test]
    fn a_record_made_on_a_day_of_leave_is_counted_as_recorded() {
        for why in [OffWork::AnnualLeave, OffWork::LeaveOfAbsence] {
            let (l, counted) = ledger(true, &day(Some(EntryKind::Times), Some(why)));
            assert_eq!(counted, Counted::Subject);
            assert_eq!((l.normal, l.rest, l.on_leave), (1, 0, 0), "{why:?}");
        }
    }

    #[test]
    fn time_recorded_during_a_leave_of_absence_without_a_schedule_is_short_of_one() {
        // Its time is held until a schedule judges it, so it is not normal.
        let mut unscheduled = day(Some(EntryKind::Times), Some(OffWork::LeaveOfAbsence));
        unscheduled.plan.kind = DayKind::NoSchedule;
        let (l, counted) = ledger(true, &unscheduled);
        assert_eq!(
            (l.normal, l.no_schedule, l.people, counted),
            (0, 1, 1, Counted::Subject)
        );
    }

    #[test]
    fn only_a_leave_of_absence_with_nothing_but_a_void_recorded_owes_no_schedule() {
        let away = Some(OffWork::LeaveOfAbsence);
        for entry in [None, Some(EntryKind::Void)] {
            let d = day(entry, away);
            assert!(!owes_schedule(d.off_work, d.entry.as_ref()), "{entry:?}");
        }
        // Anything else recorded then needs a schedule to judge it.
        for kind in [
            EntryKind::Times,
            EntryKind::Absent,
            EntryKind::ClockInOnly,
            EntryKind::OutsideWork,
            EntryKind::BusinessTrip,
        ] {
            let d = day(Some(kind), away);
            assert!(owes_schedule(d.off_work, d.entry.as_ref()), "{kind:?}");
        }
        for off_work in [None, Some(OffWork::AnnualLeave)] {
            assert!(owes_schedule(off_work, None), "{off_work:?}");
        }
    }
}
