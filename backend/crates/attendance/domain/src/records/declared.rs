// SPDX-License-Identifier: LicenseRef-Proprietary
//! Hours recorded without clock times. The entry keeps what was typed; the day's plan
//! classifies it on every read, as it does clock times, so a schedule assigned later
//! reclassifies the day. No clock time is ever invented for it.

use serde::{Deserialize, Serialize};

use super::grammar::Hours;
use super::marks::Recorded;
use super::planned_vs_actual::PlannedVsActual;
use super::recognise::Recognition;
use crate::schedule::{DayKind, DayPlan};

/// The legal daily limit (Labor Standards Act §50②): on a day with no work schedule,
/// hours above it are overtime.
pub const UNSCHEDULED_REGULAR_MINUTES: u32 = 480;
/// One day: no entry declares more.
pub const DAY_MINUTES: u32 = 1440;

/// Minutes as typed. `work`, `overtime` and `holiday` add up to the hours worked; `night`
/// is the share of them worked at night, never more hours. An entry is either holiday
/// hours or plain hours, so `work` and `holiday` are never both set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Declared {
    pub work: u16,
    pub overtime: u16,
    pub holiday: u16,
    pub night: u16,
}

impl Declared {
    #[must_use]
    pub fn total(self) -> u32 {
        u32::from(self.work) + u32::from(self.overtime) + u32::from(self.holiday)
    }

    /// The stored shape: 1 minute to 24 hours, night within it, work or holiday.
    #[must_use]
    pub fn is_valid(self) -> bool {
        (1..=DAY_MINUTES).contains(&self.total())
            && u32::from(self.night) <= self.total()
            && (self.work == 0 || self.holiday == 0)
    }

    /// Typed hours with the plain hours filled in (`+2` alone takes the planned shift).
    #[must_use]
    pub fn of(hours: Hours, work: u16) -> Self {
        let (work, holiday) = if hours.holiday { (0, work) } else { (work, 0) };
        Self {
            work,
            overtime: hours.overtime,
            holiday,
            night: hours.night,
        }
    }
}

/// How the plan splits declared hours: inside the contractual hours (`regular`) and
/// outside them, as holiday work or overtime. `shortfall` is contractual time the hours
/// do not reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Split {
    pub regular: u32,
    pub outside: u32,
    pub holiday: bool,
    pub shortfall: u32,
}

/// A planned work day keeps its contractual minutes as the regular limit; a planned day
/// off makes every hour holiday work; with no plan the typed holiday word decides and
/// plain hours count as regular up to the legal daily limit.
#[must_use]
pub fn split(plan: &DayPlan, d: Declared) -> Split {
    let total = d.total();
    let plain = u32::from(d.work) + u32::from(d.holiday);
    let regular_up_to = |limit: u32| {
        let regular = plain.min(limit);
        Split {
            regular,
            outside: total - regular,
            holiday: false,
            shortfall: limit - regular,
        }
    };
    match plan.kind {
        DayKind::Work => regular_up_to(
            plan.shift
                .as_ref()
                .map_or(0, |shift| u32::from(shift.minutes())),
        ),
        DayKind::NoSchedule if d.holiday == 0 => Split {
            shortfall: 0,
            ..regular_up_to(UNSCHEDULED_REGULAR_MINUTES)
        },
        _ => Split {
            regular: 0,
            outside: total,
            holiday: true,
            shortfall: 0,
        },
    }
}

/// Recognition of declared hours. Approvals are counted in minutes, before-work ones
/// first, as windows cannot be placed on hours that have no clock times.
#[must_use]
pub fn evaluate_declared(
    plan: &DayPlan,
    d: Declared,
    prior: u32,
    post: u32,
) -> (Recorded, Recognition) {
    let s = split(plan, d);
    let prior_approved = s.outside.min(prior);
    let post_approved = (s.outside - prior_approved).min(post);
    let approved = prior_approved + post_approved;
    (
        Recorded::Declared { holiday: s.holiday },
        Recognition {
            recorded: d.total(),
            recognised: d.total(),
            regular: s.regular,
            outside_scheduled: s.outside,
            prior_approved,
            post_approved,
            excess_open: s.outside - approved,
            approved,
            away: s.shortfall,
            approval_unused: (prior + post).saturating_sub(approved),
            ..Recognition::default()
        },
    )
}

/// Planned against declared: the night share is the one typed.
#[must_use]
pub fn declared_planned_vs_actual(plan: &DayPlan, d: Declared) -> PlannedVsActual {
    let s = split(plan, d);
    let scheduled_minutes = match (plan.kind, &plan.shift) {
        (DayKind::Work, Some(shift)) => u32::from(shift.minutes()),
        _ => 0,
    };
    let signed = |m: u32| i32::try_from(m).unwrap_or(i32::MAX);
    PlannedVsActual {
        scheduled_minutes,
        actual_worked_minutes: d.total(),
        overtime_minutes: if s.holiday { 0 } else { s.outside },
        night_minutes: u32::from(d.night),
        holiday_minutes: if s.holiday { s.outside } else { 0 },
        variance_minutes: signed(d.total()).saturating_sub(signed(scheduled_minutes)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::Shift;
    use crate::schedule::Window;

    fn plan(kind: DayKind) -> DayPlan {
        DayPlan {
            kind,
            shift: (kind == DayKind::Work).then(|| Shift {
                start: 540,
                end: 1080,
                breaks: vec![Window {
                    start: 720,
                    end: 780,
                }],
            }),
            slot_code: None,
            holiday_name: None,
            holiday_work: false,
        }
    }
    fn hours(work: u16, overtime: u16, holiday: u16, night: u16) -> Declared {
        Declared {
            work,
            overtime,
            holiday,
            night,
        }
    }

    #[test]
    fn a_work_day_keeps_contractual_minutes_regular_and_the_rest_is_overtime() {
        let work = plan(DayKind::Work);
        assert_eq!(
            split(&work, hours(600, 0, 0, 0)),
            Split {
                regular: 480,
                outside: 120,
                holiday: false,
                shortfall: 0
            }
        );
        assert_eq!(
            split(&work, hours(480, 120, 0, 0)),
            Split {
                regular: 480,
                outside: 120,
                holiday: false,
                shortfall: 0
            }
        );
        assert_eq!(split(&work, hours(360, 0, 0, 0)).shortfall, 120);
        // A holiday word on a day later planned as work counts as plain hours.
        assert_eq!(split(&work, hours(0, 0, 480, 0)).regular, 480);
    }

    #[test]
    fn with_no_schedule_the_typed_words_decide_and_regular_stops_at_eight_hours() {
        let none = plan(DayKind::NoSchedule);
        let s = split(&none, hours(600, 0, 0, 0));
        assert_eq!((s.regular, s.outside, s.holiday), (480, 120, false));
        assert_eq!(s.shortfall, 0);
        let s = split(&none, hours(480, 60, 0, 0));
        assert_eq!((s.regular, s.outside), (480, 60));
        let s = split(&none, hours(0, 120, 480, 0));
        assert_eq!((s.regular, s.outside, s.holiday), (0, 600, true));
    }

    #[test]
    fn a_planned_day_off_makes_every_hour_holiday_work() {
        for kind in [
            DayKind::WeeklyHoliday,
            DayKind::RestDay,
            DayKind::PublicHoliday,
        ] {
            let s = split(&plan(kind), hours(480, 120, 0, 0));
            assert_eq!((s.regular, s.outside, s.holiday), (0, 600, true));
        }
    }

    #[test]
    fn approvals_count_in_minutes_prior_first_and_never_beyond_the_outside_hours() {
        let work = plan(DayKind::Work);
        let (recorded, r) = evaluate_declared(&work, hours(480, 120, 0, 60), 0, 0);
        assert_eq!(recorded, Recorded::Declared { holiday: false });
        assert_eq!(
            (r.recorded, r.recognised, r.regular, r.outside_scheduled),
            (600, 600, 480, 120)
        );
        assert_eq!((r.excess_open, r.approved), (120, 0));
        let (_, r) = evaluate_declared(&work, hours(480, 120, 0, 0), 90, 60);
        assert_eq!(
            (r.prior_approved, r.post_approved, r.excess_open),
            (90, 30, 0)
        );
        assert_eq!((r.approved, r.approval_unused), (120, 30));
        let (_, r) = evaluate_declared(&work, hours(480, 0, 0, 0), 0, 0);
        assert_eq!((r.outside_scheduled, r.excess_open, r.away), (0, 0, 0));
        let (recorded, r) = evaluate_declared(&plan(DayKind::RestDay), hours(480, 0, 0, 0), 0, 0);
        assert_eq!(recorded, Recorded::Declared { holiday: true });
        assert_eq!(r.excess_open, 480);
        assert!(r.intervals.is_empty(), "no clock times are invented");
    }

    #[test]
    fn planned_vs_actual_takes_the_typed_night_share_and_splits_overtime_from_holiday() {
        let pva = declared_planned_vs_actual(&plan(DayKind::Work), hours(480, 120, 0, 90));
        assert_eq!(
            (
                pva.scheduled_minutes,
                pva.actual_worked_minutes,
                pva.overtime_minutes,
                pva.holiday_minutes,
                pva.night_minutes,
                pva.variance_minutes
            ),
            (480, 600, 120, 0, 90, 120)
        );
        let pva = declared_planned_vs_actual(&plan(DayKind::PublicHoliday), hours(0, 0, 300, 0));
        assert_eq!(
            (
                pva.scheduled_minutes,
                pva.overtime_minutes,
                pva.holiday_minutes
            ),
            (0, 0, 300)
        );
        assert_eq!(pva.variance_minutes, 300);
    }

    #[test]
    fn the_stored_shape_holds_one_day_at_most_with_night_inside_it() {
        assert!(hours(480, 120, 0, 600).is_valid());
        assert!(hours(0, 0, 1440, 0).is_valid());
        assert!(!hours(0, 0, 0, 0).is_valid());
        assert!(!hours(1440, 1, 0, 0).is_valid());
        assert!(!hours(480, 0, 0, 481).is_valid());
        assert!(!hours(240, 0, 240, 0).is_valid());
        let typed = Hours {
            work: Some(480),
            overtime: 60,
            holiday: true,
            night: 30,
        };
        assert_eq!(Declared::of(typed, 480), hours(0, 60, 480, 30));
        assert_eq!(
            serde_json::to_value(hours(1, 2, 0, 3)).unwrap(),
            serde_json::json!({"work": 1, "overtime": 2, "holiday": 0, "night": 3})
        );
        assert!(
            serde_json::from_value::<Declared>(
                serde_json::json!({"work": 1, "overtime": 0, "holiday": 0, "night": 0, "x": 1})
            )
            .is_err()
        );
    }
}
