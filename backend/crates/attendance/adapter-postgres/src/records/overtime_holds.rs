// SPDX-License-Identifier: LicenseRef-Proprietary
use std::collections::HashMap;

use console_attendance_application::overtime::OvertimeSourceRow;
use console_kernel_core::OrgId;
use console_platform_db::settings_read::overtime_approval_after_in_tx;
use sqlx::{Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::{decisions::DayRecords, overtime_register, roster::load_members};
use crate::schedule::{ScheduleStoreError, lock_months, org::load_org, universe::Universe};

/// Find unresolved actual work in an already authorized payroll roster. A cutoff
/// is an exclusive instant (midnight KST after the final included local day).
/// The caller supplies the transaction and keeps the month locks until commit.
pub async fn payroll_overtime_holds_for_employees(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employees: &[Uuid],
    first: Date,
    last: Date,
    cutoff: Option<OffsetDateTime>,
) -> Result<Vec<OvertimeSourceRow>, ScheduleStoreError> {
    if first > last {
        return Err(ScheduleStoreError::Invalid("invalid_payroll_period"));
    }
    if employees.is_empty() {
        return Ok(vec![]);
    }
    let mut months = vec![first];
    let mut month = first
        .replace_day(1)
        .map_err(|_| ScheduleStoreError::Corrupt("payroll period"))?;
    while month.year() != last.year() || month.month() != last.month() {
        month = month
            .checked_add(time::Duration::days(32))
            .and_then(|d| d.replace_day(1).ok())
            .ok_or(ScheduleStoreError::Invalid("invalid_payroll_period"))?;
        months.push(month);
    }
    lock_months(tx, org, months).await?;
    let now: OffsetDateTime = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(tx.as_mut())
        .await?;
    let passed = cutoff.filter(|instant| *instant <= now);
    let records = DayRecords::load_at(tx, org, first, last, employees, passed).await?;
    let mut relevant: Vec<_> = records
        .entries
        .iter()
        .filter(|(key, _)| {
            passed.is_some()
                || records
                    .decisions
                    .get(key)
                    .is_some_and(|d| !d.rejected.is_empty())
        })
        .collect();
    if relevant.is_empty() {
        return Ok(vec![]);
    }
    relevant.sort_by_key(|(key, _)| **key);
    let members: HashMap<_, _> = load_members(tx, first, last, Some(employees))
        .await?
        .into_iter()
        .map(|m| (m.id, m))
        .collect();
    let model = load_org(tx).await?;
    let u = Universe::load(tx, model, (first.year(), last.year())).await?;
    let mut policies = HashMap::<Uuid, Option<Date>>::new();
    let mut held = Vec::new();
    for (&(employee, date), entry) in relevant {
        let Some(p) = members.get(&employee).and_then(|m| m.on(date)) else {
            continue;
        };
        for mut row in overtime_register::rows(&u, &records, &p, date, entry) {
            if row.settlement_state == "DISPUTED" {
                held.push(row);
                continue;
            }
            if row.settlement_state != "OPEN" {
                continue;
            }
            let Some(at) = passed else {
                continue;
            };
            let confirmed = if let Some(policy) = policies.get(&employee) {
                *policy
            } else {
                let policy = overtime_approval_after_in_tx(
                    tx.as_mut(),
                    OrgId::from_uuid(org),
                    Some(employee),
                    at,
                )
                .await
                .map_err(|_| ScheduleStoreError::Corrupt("overtime approval basis"))?;
                policies.insert(employee, policy);
                policy
            };
            if confirmed.is_some_and(|confirmation| date > confirmation) {
                row.settlement_state = "HELD";
                held.push(row);
            }
        }
    }
    Ok(held)
}

pub async fn payroll_overtime_holds(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    first: Date,
    last: Date,
    cutoff: Option<OffsetDateTime>,
) -> Result<Vec<OvertimeSourceRow>, ScheduleStoreError> {
    payroll_overtime_holds_for_employees(tx, org, &[employee], first, last, cutoff).await
}
