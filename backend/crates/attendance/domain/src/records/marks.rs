//! What a person-day needs before the month can close (spec §1.1, AT §4.5).
//! ▲ blocks the close, ◆ needs a decision, ● is for reference. The
//! thresholds are the tenant's settings; an unset one is 0 (AT-11: an
//! unconfirmed notice minute detects everything and the close says so).

use serde::{Deserialize, Serialize};

use super::recognise::Recognition;
use crate::schedule::DayKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Mark {
    /// ▲ a past work day with nothing recorded.
    NoRecord,
    /// ▲ clock-in without clock-out (missing clock-out).
    MissingOut,
    /// ▲ no resolved work schedule, whether or not time has been recorded; ● for
    /// reference on a day recorded as hours, which classify themselves.
    NoSchedule,
    /// ◆ any early or late worked time outside the schedule, with no approval.
    UnapprovedExcess,
    /// ◆ work recorded on a holiday or rest day with no approval.
    WorkOnRestDay,
    /// ● late arrival · early leave · away (not worked).
    Late,
    EarlyOut,
    Away,
    /// ● absence recorded on a work day.
    Absent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Tone {
    Blocking,
    Decision,
    Info,
}

impl Mark {
    #[must_use]
    pub const fn tone(self) -> Tone {
        match self {
            Self::NoRecord | Self::MissingOut | Self::NoSchedule => Tone::Blocking,
            Self::UnapprovedExcess | Self::WorkOnRestDay => Tone::Decision,
            Self::Late | Self::EarlyOut | Self::Away | Self::Absent => Tone::Info,
        }
    }

    /// The tone on a day recorded as hours (`declared`) or not: hours classify themselves,
    /// so a missing schedule does not block them.
    #[must_use]
    pub const fn tone_on(self, declared: bool) -> Tone {
        match self {
            Self::NoSchedule if declared => Tone::Info,
            _ => self.tone(),
        }
    }
}

/// What was recorded for the day, as the marks need it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recorded {
    Nothing,
    Times,
    ClockInOnly,
    Absent,
    /// Field work · business trip: worked elsewhere, recognised as scheduled.
    Away,
    /// Hours with no clock times; `holiday` when the plan or the typed word makes them
    /// holiday work.
    Declared {
        holiday: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Thresholds {
    /// `attendance.excess.notice_minutes`: up to so many minutes clocked after a close outside the
    /// record or the schedule are listed without asking for a decision. It never hides excess.
    pub notice_minutes: u32,
    /// `attendance.late.grace_minutes`
    pub grace_minutes: u32,
    /// `attendance.entry.long_span_confirm_minutes`
    pub long_span_minutes: u32,
}

/// Marks of one person-day. `over`: what is not there would be there by now. For a day with
/// nothing recorded that is once the day has ended (A1 "the ruling comes after the work ends"),
/// for a clock-in alone once nobody leaves that shift any later.
#[must_use]
pub fn marks(
    day: DayKind,
    holiday_work: bool,
    recorded: Recorded,
    rec: &Recognition,
    over: bool,
    t: Thresholds,
) -> Vec<Mark> {
    let mut out = Vec::new();
    if day == DayKind::NoSchedule {
        out.push(Mark::NoSchedule);
    }
    let work_day = day == DayKind::Work || holiday_work;
    match recorded {
        Recorded::Nothing if over && work_day => out.push(Mark::NoRecord),
        Recorded::ClockInOnly if over => out.push(Mark::MissingOut),
        Recorded::Absent if work_day => out.push(Mark::Absent),
        // Hours carry the minutes late, early and away as entered, never a clock-in.
        Recorded::Declared { holiday } => {
            if rec.excess_open > 0 {
                out.push(if holiday {
                    Mark::WorkOnRestDay
                } else {
                    Mark::UnapprovedExcess
                });
            }
            shortfall_marks(&mut out, rec, t);
        }
        Recorded::Times if day == DayKind::NoSchedule => {}
        // Paid rest-day work still requires a recorded disposition.
        Recorded::Times if day != DayKind::Work && rec.excess_open > 0 => {
            out.push(Mark::WorkOnRestDay)
        }
        Recorded::Times => {
            if rec.excess_open > 0 {
                out.push(Mark::UnapprovedExcess);
            }
            shortfall_marks(&mut out, rec, t);
        }
        _ => {}
    }
    out
}

fn shortfall_marks(out: &mut Vec<Mark>, rec: &Recognition, t: Thresholds) {
    for (minutes, mark) in [
        (rec.late_in, Mark::Late),
        (rec.early_out, Mark::EarlyOut),
        (rec.away, Mark::Away),
    ] {
        if minutes > t.grace_minutes {
            out.push(mark);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(f: impl FnOnce(&mut Recognition)) -> Recognition {
        let mut r = Recognition::default();
        f(&mut r);
        r
    }
    const T: Thresholds = Thresholds {
        long_span_minutes: 0,
        notice_minutes: 10,
        grace_minutes: 0,
    };

    #[test]
    fn a_missing_day_blocks_only_once_it_is_past() {
        let none = Recognition::default();
        assert_eq!(
            marks(DayKind::Work, false, Recorded::Nothing, &none, true, T),
            vec![Mark::NoRecord]
        );
        assert!(marks(DayKind::Work, false, Recorded::Nothing, &none, false, T).is_empty());
        assert!(
            marks(
                DayKind::WeeklyHoliday,
                false,
                Recorded::Nothing,
                &none,
                true,
                T
            )
            .is_empty()
        );
        assert_eq!(
            marks(
                DayKind::PublicHoliday,
                true,
                Recorded::Nothing,
                &none,
                true,
                T
            ),
            vec![Mark::NoRecord]
        );
    }

    #[test]
    fn a_stay_over_the_notice_needs_a_decision_and_shortfalls_are_reference() {
        let stay = rec(|r| {
            r.recorded = 610;
            r.recognised = 480;
            r.late_unrecognised = 130;
            r.excess_open = 130;
            r.late_in = 10;
        });
        assert_eq!(
            marks(DayKind::Work, false, Recorded::Times, &stay, true, T),
            vec![Mark::UnapprovedExcess, Mark::Late]
        );
        let short = rec(|r| {
            r.late_unrecognised = 10;
            r.excess_open = 10;
        });
        assert_eq!(
            marks(DayKind::Work, false, Recorded::Times, &short, true, T),
            vec![Mark::UnapprovedExcess],
            "notice never hides worked excess"
        );
        let unset = Thresholds::default();
        assert_eq!(
            marks(DayKind::Work, false, Recorded::Times, &short, true, unset),
            vec![Mark::UnapprovedExcess]
        );
    }

    #[test]
    fn rest_day_work_and_no_schedule_and_clock_in_only() {
        let worked = rec(|r| {
            r.recorded = 240;
            r.recognised = 240;
            r.excess_open = 240;
        });
        assert_eq!(
            marks(
                DayKind::WeeklyHoliday,
                false,
                Recorded::Times,
                &worked,
                true,
                T
            ),
            vec![Mark::WorkOnRestDay]
        );
        assert_eq!(
            marks(
                DayKind::NoSchedule,
                false,
                Recorded::Times,
                &worked,
                true,
                T
            ),
            vec![Mark::NoSchedule]
        );
        assert_eq!(
            marks(
                DayKind::Work,
                false,
                Recorded::ClockInOnly,
                &worked,
                true,
                T
            ),
            vec![Mark::MissingOut]
        );
        assert!(
            marks(
                DayKind::Work,
                false,
                Recorded::ClockInOnly,
                &worked,
                false,
                T
            )
            .is_empty(),
            "still at work"
        );
        assert_eq!(
            marks(DayKind::Work, false, Recorded::Absent, &worked, true, T),
            vec![Mark::Absent]
        );
        assert_eq!(Mark::NoRecord.tone(), Tone::Blocking);
        assert_eq!(Mark::WorkOnRestDay.tone(), Tone::Decision);
    }

    #[test]
    fn declared_hours_are_late_early_or_away_as_entered_and_no_schedule_only_informs() {
        let declared = |holiday| Recorded::Declared { holiday };
        let short = rec(|r| {
            r.recorded = 360;
            r.away = 120;
            r.late_in = 30;
            r.early_out = 30;
        });
        assert_eq!(
            marks(DayKind::Work, false, declared(false), &short, true, T),
            vec![Mark::Late, Mark::EarlyOut, Mark::Away]
        );
        let over = rec(|r| r.excess_open = 120);
        assert_eq!(
            marks(DayKind::Work, false, declared(false), &over, true, T),
            vec![Mark::UnapprovedExcess]
        );
        assert_eq!(
            marks(DayKind::RestDay, false, declared(true), &over, true, T),
            vec![Mark::WorkOnRestDay]
        );
        let unscheduled = marks(DayKind::NoSchedule, false, declared(true), &over, true, T);
        assert_eq!(unscheduled, vec![Mark::NoSchedule, Mark::WorkOnRestDay]);
        assert_eq!(Mark::NoSchedule.tone_on(true), Tone::Info);
        assert_eq!(Mark::NoSchedule.tone_on(false), Tone::Blocking);
        assert_eq!(Mark::UnapprovedExcess.tone_on(true), Tone::Decision);
        assert!(
            marks(
                DayKind::NoSchedule,
                false,
                declared(false),
                &Recognition::default(),
                true,
                T
            ) == vec![Mark::NoSchedule]
        );
    }
}
