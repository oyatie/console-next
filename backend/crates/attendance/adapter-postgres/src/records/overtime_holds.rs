// SPDX-License-Identifier: LicenseRef-Proprietary
use std::collections::{BTreeSet, HashMap};

use console_attendance_application::overtime::{DeclaredHoldRow, OvertimeSourceRow};
use console_attendance_domain::close::month_of;
use console_attendance_domain::records::{EntryKind, Thresholds};
use console_kernel_core::OrgId;
use console_platform_db::settings_read::overtime_approval_after_in_tx;
use sqlx::{Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::{day::evaluate_day, decisions::DayRecords, overtime_register, roster::load_members};
use crate::schedule::universe::today_kst;
use crate::schedule::{ScheduleStoreError, org::load_org, universe::Universe};

/// Unresolved work at a payroll cutoff: windows of recorded time, and minutes of typed hours.
pub type PayrollHolds = (Vec<OvertimeSourceRow>, Vec<DeclaredHoldRow>);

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
    Ok(
        payroll_holds_for_employees(tx, org, employees, first, last, cutoff)
            .await?
            .0,
    )
}

/// Locks the months of a payroll period and of `days`, in order, until the caller commits: each
/// change of an entry, a decision or a close takes its month too. A change of a schedule or a
/// placement takes none, so one can commit beside the caller's check, which then does not see it.
/// No check of attendance follows the last approval.
///
/// A payroll check does not take the payroll key as a write of attendance does. It would hold the
/// key to its commit, and every clock-in asks for it; and an HR change asks for it with the
/// person's row locked, which a wage upload refers to.
pub async fn lock_payroll_months(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    first: Date,
    last: Date,
    days: &[Date],
) -> Result<(), ScheduleStoreError> {
    let mut months: BTreeSet<Date> = days.iter().copied().map(month_of).collect();
    let mut next = Some(month_of(first));
    while let Some(month) = next.filter(|month| *month <= last) {
        months.insert(month);
        next = month.checked_add(time::Duration::days(32)).map(month_of);
    }
    for month in months {
        crate::close_month_lock(tx, org, month).await?;
    }
    Ok(())
}

/// As [`payroll_overtime_holds_for_employees`], with typed hours: a declared day's open
/// minutes are held under the same rule as open recorded time, and never for being declared.
pub async fn payroll_holds_for_employees(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employees: &[Uuid],
    first: Date,
    last: Date,
    cutoff: Option<OffsetDateTime>,
) -> Result<PayrollHolds, ScheduleStoreError> {
    if first > last {
        return Err(ScheduleStoreError::Invalid("invalid_payroll_period"));
    }
    if employees.is_empty() {
        return Ok((vec![], vec![]));
    }
    lock_payroll_months(tx, org, first, last, &[]).await?;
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
        return Ok((vec![], vec![]));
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
    let mut declared = Vec::new();
    for (&(employee, date), entry) in relevant {
        let Some(p) = members.get(&employee).and_then(|m| m.on(date)) else {
            continue;
        };
        if entry.kind == EntryKind::Declared {
            // No window was typed and no application can name one, so only the cutoff rule applies.
            let Some(at) = passed else {
                continue;
            };
            let open = evaluate_day(
                &u,
                &p,
                date,
                Some(entry),
                &records,
                today_kst(),
                Thresholds::default(),
            )
            .recognition
            .excess_open;
            if open > 0
                && approval_basis(tx, org, employee, at, &mut policies)
                    .await?
                    .is_some_and(|c| date > c)
            {
                declared.push(DeclaredHoldRow {
                    employee_id: employee,
                    work_date: date,
                    entry_id: entry.id,
                    minutes: open,
                    settlement_state: "HELD",
                });
            }
            continue;
        }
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
            let confirmed = approval_basis(tx, org, employee, at, &mut policies).await?;
            if confirmed.is_some_and(|confirmation| date > confirmation) {
                row.settlement_state = "HELD";
                held.push(row);
            }
        }
    }
    Ok((held, declared))
}

/// The date after which the employee's overtime needed approval, as known at the cutoff.
async fn approval_basis(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    at: OffsetDateTime,
    policies: &mut HashMap<Uuid, Option<Date>>,
) -> Result<Option<Date>, ScheduleStoreError> {
    if let Some(policy) = policies.get(&employee) {
        return Ok(*policy);
    }
    let policy =
        overtime_approval_after_in_tx(tx.as_mut(), OrgId::from_uuid(org), Some(employee), at)
            .await
            .map_err(|_| ScheduleStoreError::Corrupt("overtime approval basis"))?;
    policies.insert(employee, policy);
    Ok(policy)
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
