// SPDX-License-Identifier: LicenseRef-Proprietary
//! The weekly limit on regular work over a reader's evaluated days, and which months it
//! applies to. Recognition is recomputed on every read, so the limit applies from the month
//! it took effect and never to a month before, and a month closed under the first rule
//! keeps that rule: pay already worked out never changes after the fact.

use std::collections::{HashMap, HashSet};

use console_attendance_application::records_read::EntryRead;
use console_attendance_domain::records::{
    HOLIDAY, NIGHT, OVERTIME, PlannedVsActual, RECOGNITION_RULE_V2, RECOGNITION_RULE_VERSION,
    WEEKLY_REGULAR_MINUTES, reclassify_week, sum_flag,
};
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};
use uuid::Uuid;

use super::day::{Evaluated, evaluate_day};
use super::decisions::DayRecords;
use super::roster::Member;
use super::thresholds::RecordSettings;
use crate::schedule::ScheduleStoreError;
use crate::schedule::org::Person;
use crate::schedule::universe::Universe;

/// The first day a reader of `first..` evaluates: the week holding `first` began at most
/// six days before it, whatever day the person's pattern starts its weeks on.
pub(crate) fn lead(first: Date) -> Date {
    first - Duration::days(6)
}

/// The first and last day of the weeks that hold `first..=last`, at the widest.
pub(crate) fn weeks(first: Date, last: Date) -> (Date, Date) {
    (lead(first), last + Duration::days(6))
}

/// The rule each month is classified under: the first rule before the month the weekly limit
/// took effect, and in a month closed under the first rule (a close with no snapshot, taken
/// before snapshots were, or with only first-rule ones); the weekly limit otherwise.
pub(crate) struct FirstRuleMonths {
    closed: HashSet<Date>,
    v2_from: Date,
}

impl FirstRuleMonths {
    pub(crate) async fn load(tx: &mut Transaction<'_, Postgres>) -> Result<Self, sqlx::Error> {
        let closed: Vec<Date> = sqlx::query_scalar(
            "SELECT DISTINCT c.month FROM attendance_month_closes c \
             WHERE NOT EXISTS (SELECT 1 FROM attendance_close_snapshots s \
                               WHERE s.org_id = c.org_id AND s.close_id = c.id AND s.rule_version <> $1)",
        )
        .bind(RECOGNITION_RULE_VERSION)
        .fetch_all(tx.as_mut())
        .await?;
        // The month this release took effect, as its migration recorded it.
        let v2_from = sqlx::query_scalar(
            "SELECT effective_month FROM attendance_recognition_rules WHERE rule_version = $1",
        )
        .bind(RECOGNITION_RULE_V2)
        .fetch_one(tx.as_mut())
        .await?;
        Ok(Self {
            closed: closed.into_iter().collect(),
            v2_from,
        })
    }

    /// The rule a day of `month` (its first day) is classified under.
    pub(crate) fn rule(&self, month: Date) -> &'static str {
        if month < self.v2_from || self.closed.contains(&month) {
            RECOGNITION_RULE_VERSION
        } else {
            RECOGNITION_RULE_V2
        }
    }

    pub(crate) fn weekly(&self, date: Date) -> bool {
        self.rule(date.replace_day(1).unwrap_or(date)) == RECOGNITION_RULE_V2
    }
}

/// What a week's regular minutes are held to: a part-time contract's daily and weekly
/// scheduled minutes (Fixed-Term and Part-Time Workers Act art. 6), else 40 hours a week on
/// top of the day's own limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limits {
    daily: Option<u32>,
    weekly: u32,
}

const FULL_TIME: Limits = Limits {
    daily: None,
    weekly: WEEKLY_REGULAR_MINUTES,
};

/// The part-time contracts in force over a reader's days, by person: from when their terms
/// apply, until when, and their daily and weekly scheduled minutes.
#[derive(Default)]
pub(crate) struct PartTime(HashMap<Uuid, Vec<Terms>>);

/// From when part-time terms apply, until when, and their daily and weekly scheduled minutes.
type Terms = (Date, Option<Date>, Option<u32>, u32);

impl PartTime {
    /// A part-time contract that states no weekly minutes is left out, and one that states no
    /// daily minutes has no daily limit: nothing says the person's own hours, so the
    /// statutory limits stand.
    pub(crate) async fn load(
        tx: &mut Transaction<'_, Postgres>,
        people: &[Uuid],
        first: Date,
        last: Date,
    ) -> Result<Self, sqlx::Error> {
        type Row = (Uuid, Date, Option<Date>, Option<i32>, i32);
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT c.employee_id, COALESCE(c.terms_effective_from, c.start_date), c.end_date, \
                    c.daily_minutes, c.weekly_minutes \
             FROM employee_contracts c \
             WHERE c.employee_id = ANY($1) AND c.kind = 'PART_TIME' AND c.weekly_minutes IS NOT NULL \
               AND c.start_date <= $3 AND (c.end_date IS NULL OR c.end_date >= $2) \
               AND NOT EXISTS (SELECT 1 FROM employee_contracts s WHERE s.org_id = c.org_id \
                               AND s.employee_id = c.employee_id AND s.supersedes_id = c.id)",
        )
        .bind(people)
        .bind(first)
        .bind(last)
        .fetch_all(tx.as_mut())
        .await?;
        let mut by_person: HashMap<Uuid, Vec<_>> = HashMap::new();
        for (person, from, until, daily, weekly) in rows {
            let minutes = |m: i32| u32::try_from(m).unwrap_or(0);
            by_person.entry(person).or_default().push((
                from,
                until,
                daily.map(minutes),
                minutes(weekly),
            ));
        }
        Ok(Self(by_person))
    }

    /// Past these minutes the work of a week `person` was first placed in on `date` is overtime.
    pub(crate) fn weekly_minutes(&self, person: Uuid, date: Date) -> u32 {
        self.limits(person, date).weekly
    }

    /// What [`apply`] needs to know of the day on which `p` is placed.
    pub(crate) fn key(&self, u: &Universe, p: &Person, date: Date) -> (Date, Date, Limits) {
        (date, u.week_start(p, date), self.limits(p.id, date))
    }

    /// The limits of `person` on `date`: the latest part-time terms in force, never above 40
    /// hours a week.
    fn limits(&self, person: Uuid, date: Date) -> Limits {
        self.0
            .get(&person)
            .and_then(|terms| {
                terms
                    .iter()
                    .filter(|(from, until, ..)| *from <= date && until.is_none_or(|u| u >= date))
                    .max_by_key(|(from, ..)| *from)
            })
            .map_or(FULL_TIME, |(_, _, daily, weekly)| Limits {
                daily: *daily,
                weekly: (*weekly).min(WEEKLY_REGULAR_MINUTES),
            })
    }
}

/// Applies the limits to one person's days, in date order. `keys` holds each day's date, the
/// first day of its week as the person's pattern counts weeks, and its limits; a week takes
/// the limits of its first day. Every day counts toward its week; only the days `weekly`
/// admits take the result, so a first-rule day keeps its own classification while still
/// filling the week.
pub(crate) fn apply<T>(
    days: &mut [T],
    keys: &[(Date, Date, Limits)],
    pva: impl Fn(&mut T) -> &mut PlannedVsActual,
    weekly: impl Fn(Date) -> bool,
) {
    let mut i = 0;
    while i < days.len() {
        let (_, week, limits) = keys[i];
        let end = i + keys[i..].iter().take_while(|k| k.1 == week).count();
        let mut buckets: Vec<[u32; 8]> = days[i..end].iter_mut().map(|d| pva(d).buckets).collect();
        if let Some(daily) = limits.daily {
            for day in &mut buckets {
                reclassify_week(std::slice::from_mut(day), daily);
            }
        }
        reclassify_week(&mut buckets, limits.weekly);
        for ((day, b), key) in days[i..end].iter_mut().zip(buckets).zip(&keys[i..end]) {
            if weekly(key.0) {
                let p = pva(day);
                p.buckets = b;
                p.overtime_minutes = sum_flag(&b, OVERTIME);
                p.night_minutes = sum_flag(&b, NIGHT);
                p.holiday_minutes = sum_flag(&b, HOLIDAY);
            }
        }
        i = end;
    }
}

/// One evaluated day of a person: the date, where they were placed, the evaluation, the entry.
pub(crate) type PersonDay = (Date, Person, Evaluated, Option<EntryRead>);

/// One person's days from `lead` to `last`, evaluated as every reader evaluates them, with
/// the weekly limit applied to the days `weekly` admits. Takes each day's entry out of
/// `records`. `lead` is [`lead`] of the first day the caller shows.
#[allow(clippy::too_many_arguments)]
pub(crate) fn person_days(
    u: &Universe,
    m: &Member,
    lead: Date,
    last: Date,
    records: &mut DayRecords,
    settings: &RecordSettings,
    today: Date,
    part_time: &PartTime,
    weekly: impl Fn(Date) -> bool,
) -> Result<Vec<PersonDay>, ScheduleStoreError> {
    let (mut days, mut keys) = (Vec::new(), Vec::new());
    let mut d = lead;
    while d <= last {
        if let Some(p) = m.on(d) {
            let entry = records.entries.remove(&(m.id, d));
            let thresholds = settings.for_entity(p.legal_entity_id)?;
            let e = evaluate_day(u, &p, d, entry.as_ref(), records, today, thresholds);
            keys.push(part_time.key(u, &p, d));
            days.push((d, p, e, entry));
        }
        d += Duration::days(1);
    }
    apply(&mut days, &keys, |x| &mut x.2.planned_vs_actual, weekly);
    Ok(days)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    /// Seven 8-hour days from Wednesday 2026-10-14, each keyed to `week` of its date.
    fn overtime(week: impl Fn(Date) -> Date) -> Vec<u32> {
        let first = date!(2026 - 10 - 14);
        let dates: Vec<Date> = (0..7).map(|i| first + Duration::days(i)).collect();
        let mut days: Vec<PlannedVsActual> = dates
            .iter()
            .map(|_| {
                let mut p = PlannedVsActual::default();
                p.buckets[0] = 480;
                p
            })
            .collect();
        let keys: Vec<_> = dates.iter().map(|d| (*d, week(*d), FULL_TIME)).collect();
        apply(&mut days, &keys, |p| p, |_| true);
        days.iter().map(|p| p.overtime_minutes).collect()
    }

    #[test]
    fn a_week_that_starts_on_wednesday_splits_the_limit_there() {
        let wednesday = date!(2026 - 10 - 14);
        assert_eq!(overtime(|_| wednesday), [0, 0, 0, 0, 0, 480, 480]);
        // Counted from Monday, Wednesday to Sunday and Monday to Tuesday stay within 40 hours.
        let monday = |d: Date| d - Duration::days(i64::from(d.weekday().number_days_from_monday()));
        assert_eq!(overtime(monday), [0; 7]);
    }

    #[test]
    fn a_part_time_week_takes_its_contracts_daily_and_weekly_minutes() {
        let first = date!(2026 - 10 - 12);
        let terms = PartTime(HashMap::from([(
            Uuid::nil(),
            vec![(first, None, Some(360), 1800)],
        )]));
        let limits = terms.limits(Uuid::nil(), first);
        assert_eq!(
            (limits, terms.limits(Uuid::new_v4(), first)),
            (
                Limits {
                    daily: Some(360),
                    weekly: 1800
                },
                FULL_TIME
            )
        );
        // Five 7-hour days: an hour a day past the contract's 6.
        let mut days = vec![
            {
                let mut p = PlannedVsActual::default();
                p.buckets[0] = 420;
                p
            };
            5
        ];
        let keys: Vec<_> = (0..5)
            .map(|i| (first + Duration::days(i), first, limits))
            .collect();
        apply(&mut days, &keys, |p| p, |_| true);
        assert_eq!(days.iter().map(|p| p.overtime_minutes).sum::<u32>(), 300);
    }
}
