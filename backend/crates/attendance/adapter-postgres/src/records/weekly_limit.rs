// SPDX-License-Identifier: LicenseRef-Proprietary
//! The weekly limit on regular work over a reader's evaluated days, and which months it
//! applies to. Recognition is recomputed on every read, so a month closed before the limit
//! existed keeps the first rule: its pay does not change after the fact.

use std::collections::HashSet;

use console_attendance_application::records_read::EntryRead;
use console_attendance_domain::records::{
    HOLIDAY, NIGHT, OVERTIME, PlannedVsActual, RECOGNITION_RULE_V2, RECOGNITION_RULE_VERSION,
    WEEKLY_REGULAR_MINUTES, reclassify_week, sum_flag,
};
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};

use super::day::{Evaluated, evaluate_day};
use super::decisions::DayRecords;
use super::roster::Member;
use super::thresholds::RecordSettings;
use crate::schedule::ScheduleStoreError;
use crate::schedule::org::Person;
use crate::schedule::universe::Universe;

/// The Monday a week starts on.
pub(crate) fn week_start(date: Date) -> Date {
    date - Duration::days(i64::from(date.weekday().number_days_from_monday()))
}

/// Months closed under the first rule: a close with no snapshot (closed before snapshots
/// were taken), or with only first-rule ones.
pub(crate) struct FirstRuleMonths(HashSet<Date>);

impl FirstRuleMonths {
    pub(crate) async fn load(tx: &mut Transaction<'_, Postgres>) -> Result<Self, sqlx::Error> {
        let months: Vec<Date> = sqlx::query_scalar(
            "SELECT DISTINCT c.month FROM attendance_month_closes c \
             WHERE NOT EXISTS (SELECT 1 FROM attendance_close_snapshots s \
                               WHERE s.org_id = c.org_id AND s.close_id = c.id AND s.rule_version <> $1)",
        )
        .bind(RECOGNITION_RULE_VERSION)
        .fetch_all(tx.as_mut())
        .await?;
        Ok(Self(months.into_iter().collect()))
    }

    /// The rule a day of `month` (its first day) is classified under.
    pub(crate) fn rule(&self, month: Date) -> &'static str {
        if self.0.contains(&month) {
            RECOGNITION_RULE_VERSION
        } else {
            RECOGNITION_RULE_V2
        }
    }

    pub(crate) fn weekly(&self, date: Date) -> bool {
        self.rule(date.replace_day(1).unwrap_or(date)) == RECOGNITION_RULE_V2
    }
}

/// Applies the weekly limit to one person's days, in date order. Every day counts toward
/// its week; only the days `weekly` admits take the result, so a first-rule day keeps its
/// own classification while still filling the week.
pub(crate) fn apply<T>(
    days: &mut [T],
    date: impl Fn(&T) -> Date,
    pva: impl Fn(&mut T) -> &mut PlannedVsActual,
    weekly: impl Fn(Date) -> bool,
) {
    let mut i = 0;
    while i < days.len() {
        let week = week_start(date(&days[i]));
        let end = i + days[i..]
            .iter()
            .take_while(|d| week_start(date(d)) == week)
            .count();
        let mut buckets: Vec<[u32; 8]> = days[i..end].iter_mut().map(|d| pva(d).buckets).collect();
        reclassify_week(&mut buckets, WEEKLY_REGULAR_MINUTES);
        for (day, b) in days[i..end].iter_mut().zip(buckets) {
            if weekly(date(day)) {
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
/// `records`. `lead` is the Monday before the first day the caller shows.
#[allow(clippy::too_many_arguments)]
pub(crate) fn person_days(
    u: &Universe,
    m: &Member,
    lead: Date,
    last: Date,
    records: &mut DayRecords,
    settings: &RecordSettings,
    today: Date,
    weekly: impl Fn(Date) -> bool,
) -> Result<Vec<PersonDay>, ScheduleStoreError> {
    let mut days = Vec::new();
    let mut d = lead;
    while d <= last {
        if let Some(p) = m.on(d) {
            let entry = records.entries.remove(&(m.id, d));
            let thresholds = settings.for_entity(p.legal_entity_id)?;
            let e = evaluate_day(u, &p, d, entry.as_ref(), records, today, thresholds);
            days.push((d, p, e, entry));
        }
        d += Duration::days(1);
    }
    apply(&mut days, |x| x.0, |x| &mut x.2.planned_vs_actual, weekly);
    Ok(days)
}
