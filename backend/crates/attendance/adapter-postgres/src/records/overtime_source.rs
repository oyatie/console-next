// SPDX-License-Identifier: LicenseRef-Proprietary
use console_attendance_application::overtime::OvertimeWorkSource;
use console_attendance_domain::records::{IntervalCategory, IntervalReason, Thresholds};
use console_attendance_domain::schedule::{DayKind, Window};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::day::evaluate_day;
use super::decisions::DayRecords;
use super::overtime_holds::lock_payroll_months;
use super::roster::load_members;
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

/// Verify a payroll claim in its caller's RLS-armed transaction. The same lock
/// serializes official entry corrections and decision reversals through commit.
pub async fn verify_overtime_source(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    work: &OvertimeWorkSource,
) -> Result<bool, ScheduleStoreError> {
    verify(tx, org, work, None).await
}

/// As above, additionally require the requested pay component on every minute.
pub async fn verify_overtime_component(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    work: &OvertimeWorkSource,
    component: &str,
) -> Result<bool, ScheduleStoreError> {
    verify(tx, org, work, Some(component)).await
}

async fn verify(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    work: &OvertimeWorkSource,
    component: Option<&str>,
) -> Result<bool, ScheduleStoreError> {
    let start = work.from_minutes;
    let end = work.to_minutes;
    if !(0..2880).contains(&start) || end <= start || end > 2880 {
        return Ok(false);
    }
    let date = work.work_date;
    lock_payroll_months(tx, org, date, date, &[]).await?;
    let records = DayRecords::load(tx, org, date, date, &[work.employee_id]).await?;
    let key = (work.employee_id, date);
    let Some(entry) = records
        .entries
        .get(&key)
        .filter(|entry| entry.id == work.entry_id)
    else {
        return Ok(false);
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
        return Ok(false);
    }
    let Some(person) = load_members(tx, date, date, Some(&[work.employee_id]))
        .await?
        .pop()
        .and_then(|m| m.on(date))
    else {
        return Ok(false);
    };
    let model = load_org(tx).await?;
    let u = Universe::load(tx, model, (date.year(), date.year())).await?;
    let day = evaluate_day(
        &u,
        &person,
        date,
        Some(entry),
        &records,
        today_kst(),
        Thresholds::default(),
    );
    if component == Some("NIGHT")
        && !Window::NIGHT_PERIODS
            .iter()
            .any(|&(s, e)| i32::from(s) <= start && end <= i32::from(e))
    {
        return Ok(false);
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
    Ok(verified == end - start)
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
