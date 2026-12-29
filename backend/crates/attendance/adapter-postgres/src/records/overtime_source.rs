// SPDX-License-Identifier: LicenseRef-Proprietary
use console_attendance_application::overtime::OvertimeWorkSource;
use console_attendance_domain::close::month_of;
use console_attendance_domain::records::{IntervalCategory, IntervalReason, Thresholds};
use console_attendance_domain::schedule::{DayKind, Window};
use sqlx::{Postgres, Transaction};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use time::Date;
use uuid::Uuid;

use super::day::evaluate_day;
use super::decisions::DayRecords;
use super::overtime_holds::lock_payroll_months;
use super::roster::{Member, load_members};
use crate::schedule::{
    ScheduleStoreError,
    org::load_org,
    universe::{Universe, today_kst},
};

pub(super) fn pay_component(category: IntervalCategory, day: DayKind) -> Option<&'static str> {
    match (category, day) {
        (IntervalCategory::Overtime, _) | (IntervalCategory::Holiday, DayKind::RestDay) => {
            Some("OVERTIME")
        }
        (IntervalCategory::Holiday, _) => Some("HOLIDAY"),
        _ => None,
    }
}

/// Verify payroll claims in their caller's RLS-armed transaction. The same lock
/// serializes official entry corrections and decision reversals through commit.
pub async fn verify_overtime_source(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    work: &OvertimeWorkSource,
) -> Result<bool, ScheduleStoreError> {
    verify(tx, org, &[(work, None)]).await
}

/// As above, additionally require the requested pay component on every minute of each claim.
pub async fn verify_overtime_components(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    claims: &[(&OvertimeWorkSource, &str)],
) -> Result<bool, ScheduleStoreError> {
    let claims: Vec<_> = claims.iter().map(|&(work, c)| (work, Some(c))).collect();
    verify(tx, org, &claims).await
}

type Claim<'a> = (&'a OvertimeWorkSource, Option<&'a str>);

/// Reads each month that has claims once, whatever their number, and checks every claim in it.
async fn verify(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    claims: &[Claim<'_>],
) -> Result<bool, ScheduleStoreError> {
    let mut months: BTreeMap<Date, Vec<Claim<'_>>> = BTreeMap::new();
    for &(work, component) in claims {
        let (start, end) = (work.from_minutes, work.to_minutes);
        if !(0..2880).contains(&start) || end <= start || end > 2880 {
            return Ok(false);
        }
        let month = months.entry(month_of(work.work_date)).or_default();
        month.push((work, component));
    }
    let held: Vec<Date> = months.keys().copied().collect();
    let (Some(&first), Some(&last)) = (held.first(), held.last()) else {
        return Ok(true);
    };
    lock_payroll_months(tx, org, first, first, &held).await?;
    let model = load_org(tx).await?;
    let u = Universe::load(tx, model, (first.year(), last.year())).await?;
    for (month, claims) in &months {
        let people: BTreeSet<Uuid> = claims.iter().map(|(work, _)| work.employee_id).collect();
        let people: Vec<Uuid> = people.into_iter().collect();
        let days = claims.iter().map(|(work, _)| work.work_date);
        let (first, last) = (
            days.clone().min().unwrap_or(*month),
            days.max().unwrap_or(*month),
        );
        let records = DayRecords::load(tx, org, first, last, &people).await?;
        let members: HashMap<Uuid, Member> = load_members(tx, first, last, Some(&people))
            .await?
            .into_iter()
            .map(|member| (member.id, member))
            .collect();
        for claim in claims {
            if !holds(&u, &records, &members, claim) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Whether the claim names the day's current entry and a decision that covers it, and every minute
/// of it was recognised as approved work of the component.
fn holds(
    u: &Universe,
    records: &DayRecords,
    members: &HashMap<Uuid, Member>,
    &(work, component): &Claim<'_>,
) -> bool {
    let (start, end, date) = (work.from_minutes, work.to_minutes, work.work_date);
    let key = (work.employee_id, date);
    let Some(entry) = records
        .entries
        .get(&key)
        .filter(|entry| entry.id == work.entry_id)
    else {
        return false;
    };
    let covered = records.decisions.get(&key).is_some_and(|d| {
        d.approved_sources.iter().any(|(kind, id, w, _)| {
            *kind == work.evidence_kind
                && *id == work.evidence_id
                && i32::from(w.start) <= start
                && end <= i32::from(w.end)
        })
    });
    if !covered {
        return false;
    }
    let Some(person) = members.get(&work.employee_id).and_then(|m| m.on(date)) else {
        return false;
    };
    let day = evaluate_day(
        u,
        &person,
        date,
        Some(entry),
        records,
        today_kst(),
        Thresholds::default(),
    );
    if component == Some("NIGHT")
        && !Window::NIGHT_PERIODS
            .iter()
            .any(|&(s, e)| i32::from(s) <= start && end <= i32::from(e))
    {
        return false;
    }
    let verified: i32 = day
        .intervals
        .iter()
        .filter(|i| {
            matches!(
                i.category,
                IntervalCategory::Overtime | IntervalCategory::Holiday
            ) && matches!(
                i.reason_code,
                IntervalReason::PriorApprovedOvertime | IntervalReason::PostApprovedOvertime
            )
        })
        .filter(|i| match component {
            None | Some("NIGHT") => true,
            Some(c) => pay_component(i.category, day.plan.kind) == Some(c),
        })
        .map(|i| (i32::from(i.end).min(end) - i32::from(i.start).max(start)).max(0))
        .sum();
    verified == end - start
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regular_day_off_does_not_authorize_a_holiday_component() {
        assert_eq!(
            pay_component(IntervalCategory::Holiday, DayKind::RestDay),
            Some("OVERTIME")
        );
        assert_eq!(
            pay_component(IntervalCategory::Holiday, DayKind::PublicHoliday),
            Some("HOLIDAY")
        );
        assert_eq!(
            pay_component(IntervalCategory::Break, DayKind::PublicHoliday),
            None
        );
    }
}
