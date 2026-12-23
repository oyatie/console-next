// SPDX-License-Identifier: LicenseRef-Proprietary
//! Hours recorded without clock times. The entry keeps worked minutes as entered, in
//! buckets by the flags each minute carries (overtime, night, holiday), beside the break
//! and the minutes late, early and away. The day's plan classifies them on every read, as
//! it does clock times, so a schedule assigned later reclassifies an open day. No clock
//! time is ever invented for them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::grammar::Hours;
use super::marks::Recorded;
use super::planned_vs_actual::PlannedVsActual;
use super::recognise::Recognition;
use crate::schedule::{DayKind, DayPlan};

/// The legal daily limit (Labor Standards Act §50②, and §56② for holiday work): with no
/// work schedule, and on holiday work, minutes past it are overtime.
pub const UNSCHEDULED_REGULAR_MINUTES: u32 = 480;
/// One day: no entry declares more.
pub const DAY_MINUTES: u32 = 1440;

/// Flag bits of a bucket index: a worked minute is night, overtime and holiday work in
/// any combination, so it counts once whatever its flags.
pub const NIGHT: usize = 1;
pub const OVERTIME: usize = 2;
pub const HOLIDAY: usize = 4;
/// The stored key of each bucket, by index.
pub const BUCKET_KEYS: [&str; 8] = [
    "plain",
    "night",
    "overtime",
    "overtime_night",
    "holiday",
    "holiday_night",
    "holiday_overtime",
    "holiday_overtime_night",
];
const EXTRA_KEYS: [&str; 4] = ["break", "late", "early", "away"];

/// Minutes as entered. `work` is worked minutes by bucket index (`NIGHT | OVERTIME |
/// HOLIDAY`); `rest` is the break taken; `late`, `early` and `away` are contractual
/// minutes not worked. Stored as an object of the non-zero keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(try_from = "BTreeMap<String, u16>", into = "BTreeMap<String, u16>")]
pub struct Declared {
    pub work: [u16; 8],
    pub rest: u16,
    pub late: u16,
    pub early: u16,
    pub away: u16,
}

impl TryFrom<BTreeMap<String, u16>> for Declared {
    type Error = String;
    fn try_from(map: BTreeMap<String, u16>) -> Result<Self, Self::Error> {
        let mut d = Self::default();
        for (key, minutes) in map {
            if let Some(i) = BUCKET_KEYS.iter().position(|k| *k == key) {
                d.work[i] = minutes;
                continue;
            }
            *match key.as_str() {
                "break" => &mut d.rest,
                "late" => &mut d.late,
                "early" => &mut d.early,
                "away" => &mut d.away,
                _ => return Err(format!("unknown key {key}")),
            } = minutes;
        }
        Ok(d)
    }
}

impl From<Declared> for BTreeMap<String, u16> {
    fn from(d: Declared) -> Self {
        let extra = [d.rest, d.late, d.early, d.away];
        BUCKET_KEYS
            .iter()
            .zip(d.work)
            .chain(EXTRA_KEYS.iter().zip(extra))
            .filter(|(_, m)| *m > 0)
            .map(|(k, m)| ((*k).to_owned(), m))
            .collect()
    }
}

impl Declared {
    #[must_use]
    pub fn total(self) -> u32 {
        self.work.iter().map(|m| u32::from(*m)).sum()
    }

    /// The stored shape: 1 minute to 24 hours worked, every other field within a day.
    #[must_use]
    pub fn is_valid(self) -> bool {
        let day = |m: u16| u32::from(m) <= DAY_MINUTES;
        (1..=DAY_MINUTES).contains(&self.total())
            && self.work.iter().all(|m| day(*m))
            && [self.rest, self.late, self.early, self.away]
                .into_iter()
                .all(day)
    }

    /// Typed hours as buckets (`+2` alone takes the planned shift as `work`). Overtime on
    /// holiday hours is not entered: the limit derives it. Night is the share of the
    /// hours worked last, so it comes off the overtime first.
    #[must_use]
    pub fn of(hours: Hours, work: u16) -> Self {
        let mut d = Self::default();
        if hours.holiday {
            let total = work.saturating_add(hours.overtime);
            let night = hours.night.min(total);
            d.work[HOLIDAY] = total - night;
            d.work[HOLIDAY | NIGHT] = night;
        } else {
            let late_night = hours.night.min(hours.overtime);
            let early_night = (hours.night - late_night).min(work);
            d.work[OVERTIME | NIGHT] = late_night;
            d.work[OVERTIME] = hours.overtime - late_night;
            d.work[NIGHT] = early_night;
            d.work[0] = work - early_night;
        }
        d
    }
}

/// Minutes in the buckets carrying `flag`.
#[must_use]
pub fn sum_flag(buckets: &[u32; 8], flag: usize) -> u32 {
    (0..8).filter(|i| i & flag != 0).map(|i| buckets[i]).sum()
}

/// Whether work on a day of this kind is holiday work: a weekly, public or contractual
/// holiday. A rest day is not; neither is a day with no schedule, where the entry decides.
#[must_use]
pub fn holiday_kind(kind: DayKind) -> bool {
    matches!(
        kind,
        DayKind::WeeklyHoliday
            | DayKind::PublicHoliday
            | DayKind::SubstituteHoliday
            | DayKind::ElectionDay
            | DayKind::LaborDay
            | DayKind::ContractualHoliday
    )
}

/// Moves up to `minutes` from bucket `from` to bucket `to`; returns what moved.
pub(super) fn shift_minutes(b: &mut [u32; 8], from: usize, to: usize, minutes: u32) -> u32 {
    let moved = b[from].min(minutes);
    b[from] -= moved;
    b[to] += moved;
    moved
}

/// Declared hours against the day's plan. `buckets` are the classified minutes;
/// `outside` is what needs an overtime approval; `split` is what the limit moved into
/// overtime beyond what was entered as overtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Classified {
    pub buckets: [u32; 8],
    pub regular: u32,
    pub outside: u32,
    /// Recorded as holiday work, for the marks.
    pub holiday: bool,
    /// Contractual minutes of a planned work day the hours do not reach.
    pub shortfall: u32,
    pub split: u32,
    /// Minutes entered as holiday work on a planned day that is not a holiday (a rest
    /// day), kept as entered and counted as other work.
    pub not_holiday: u32,
}

/// The plan decides holiday work: a planned weekly, public or contractual holiday makes
/// every minute holiday work, a planned work day or rest day none, and with no plan the
/// entry decides. A day has one limit across all its work: the contractual minutes of a
/// planned work day, else 8 hours. Holiday work counts first, so minutes past the limit
/// come off other work before holiday work, and off night minutes first within each, as
/// night hours are the last of a day. Minutes carry no clock times, so this order stands in
/// for the order they were worked in.
/// Any planned day off needs an approval for all of its work, as clock times do.
#[must_use]
pub fn classify(plan: &DayPlan, d: Declared) -> Classified {
    let mut b = d.work.map(u32::from);
    let entered_overtime = sum_flag(&b, OVERTIME);
    let entered_holiday = sum_flag(&b, HOLIDAY);
    let holiday_flag = match plan.kind {
        DayKind::NoSchedule => None,
        kind => Some(holiday_kind(kind)),
    };
    for i in 0..8 {
        let to = match holiday_flag {
            Some(true) => i | HOLIDAY,
            Some(false) => i & !HOLIDAY,
            None => i,
        };
        // Overtime on holiday work is derived, never entered.
        let to = if to & HOLIDAY != 0 {
            to & !OVERTIME
        } else {
            to
        };
        if to != i {
            let m = b[i];
            shift_minutes(&mut b, i, to, m);
        }
    }
    // shortcut: typed days keep bucket totals only, so ranges use holiday-first, not time order; store line order if a cross-midnight holiday case needs it.
    let limit = match (plan.kind, &plan.shift) {
        (DayKind::Work, shift) => shift.as_ref().map_or(0, |s| u32::from(s.minutes())),
        _ => UNSCHEDULED_REGULAR_MINUTES,
    };
    let mut excess = (b[0] + b[NIGHT] + b[HOLIDAY] + b[HOLIDAY | NIGHT]).saturating_sub(limit);
    for (from, to) in [
        (NIGHT, OVERTIME | NIGHT),
        (0, OVERTIME),
        (HOLIDAY | NIGHT, HOLIDAY | OVERTIME | NIGHT),
        (HOLIDAY, HOLIDAY | OVERTIME),
    ] {
        excess -= shift_minutes(&mut b, from, to, excess);
    }
    let total: u32 = b.iter().sum();
    let day_off = !matches!(plan.kind, DayKind::Work | DayKind::NoSchedule);
    let outside = if day_off {
        total
    } else {
        (0..8)
            .filter(|i| i & (OVERTIME | HOLIDAY) != 0)
            .map(|i| b[i])
            .sum()
    };
    let regular = total - outside;
    Classified {
        buckets: b,
        regular,
        outside,
        holiday: day_off || sum_flag(&b, HOLIDAY) > 0,
        shortfall: if plan.kind == DayKind::Work {
            limit.saturating_sub(regular)
        } else {
            0
        },
        split: sum_flag(&b, OVERTIME).saturating_sub(entered_overtime),
        not_holiday: if holiday_flag == Some(false) {
            entered_holiday
        } else {
            0
        },
    }
}

/// Recognition of declared hours. Approvals are counted in minutes, before-work ones
/// first, as windows cannot be placed on hours that have no clock times. Late, early and
/// away are as entered; a shortfall nobody explained counts as away.
#[must_use]
pub fn evaluate_declared(
    plan: &DayPlan,
    d: Declared,
    prior: u32,
    post: u32,
) -> (Recorded, Recognition) {
    let c = classify(plan, d);
    let prior_approved = c.outside.min(prior);
    let post_approved = (c.outside - prior_approved).min(post);
    let approved = prior_approved + post_approved;
    let (late, early, away) = (u32::from(d.late), u32::from(d.early), u32::from(d.away));
    (
        Recorded::Declared { holiday: c.holiday },
        Recognition {
            recorded: d.total(),
            recognised: d.total(),
            regular: c.regular,
            outside_scheduled: c.outside,
            prior_approved,
            post_approved,
            excess_open: c.outside - approved,
            approved,
            late_in: late,
            early_out: early,
            away: away + c.shortfall.saturating_sub(late + early + away),
            approval_unused: (prior + post).saturating_sub(approved),
            ..Recognition::default()
        },
    )
}

/// Planned against declared: the classified buckets, and the sums of those carrying
/// each flag.
#[must_use]
pub fn declared_planned_vs_actual(plan: &DayPlan, d: Declared) -> PlannedVsActual {
    let c = classify(plan, d);
    let scheduled_minutes = match (plan.kind, &plan.shift) {
        (DayKind::Work, Some(shift)) => u32::from(shift.minutes()),
        _ => 0,
    };
    let signed = |m: u32| i32::try_from(m).unwrap_or(i32::MAX);
    PlannedVsActual {
        scheduled_minutes,
        actual_worked_minutes: d.total(),
        overtime_minutes: sum_flag(&c.buckets, OVERTIME),
        night_minutes: sum_flag(&c.buckets, NIGHT),
        holiday_minutes: sum_flag(&c.buckets, HOLIDAY),
        variance_minutes: signed(d.total()).saturating_sub(signed(scheduled_minutes)),
        buckets: c.buckets,
    }
}

#[cfg(test)]
#[path = "declared_tests.rs"]
mod tests;
