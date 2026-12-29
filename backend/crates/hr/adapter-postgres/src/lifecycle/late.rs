// SPDX-License-Identifier: LicenseRef-Proprietary
//! A transfer recorded late, for a day before an order that already gave a department, is a step of
//! the history: it left the department of its own day, and the present one stays what the order of
//! the latest day says. Which orders give a department is read as the organisation chart does.

use console_hr_domain::lifecycle::event::{
    EmployeeForLifecycle, NormalizedEmployeeLifecycleTransition,
};
use console_hr_domain::text::parse_yyyy_mm_dd;
use console_kernel_core::KernelError;
use serde::Serialize;
use sqlx::{Postgres, Row, Transaction};
use time::Date;
use uuid::Uuid;

use super::prepare::LifecycleTarget;
use super::title_reason::coded;
use crate::HrError;
use crate::clock::today_kst;

type Department = (Option<Uuid>, Option<String>);

/// What the record keeps although an order named another value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeptValue {
    /// `org_unit`.
    pub field: &'static str,
    pub value: Option<String>,
}

/// The departments of somebody whom an order of a later day than `on` gave one: on that day, and
/// the one the order of the latest day gave. An order that is `replaced` counts no more.
pub(super) async fn departments_around(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    on: Date,
    replaced: Option<Uuid>,
) -> Result<Option<(Department, Department)>, HrError> {
    let row = sqlx::query(concat!(
        "WITH orders AS (SELECT l.id,",
        console_platform_db::act_day!("l"),
        "AS on_day, \
             COALESCE(l.applied_at, l.created_at) AS recorded_at, \
             l.from_org_unit_id, l.from_org_unit, l.to_org_unit_id, l.to_org_unit \
           FROM employee_lifecycle_events l \
           WHERE l.org_id = $1 AND l.employee_id = $2 AND l.id IS DISTINCT FROM $4 \
             AND l.state = 'APPLIED' AND l.event_type <> 'RESCIND' \
             AND (l.to_org_unit_id IS NOT NULL OR l.to_org_unit IS DISTINCT FROM l.from_org_unit) \
             AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events v \
                             WHERE v.org_id = l.org_id AND v.voids_event_id = l.id)) \
         SELECT CASE WHEN h.on_day > $3 THEN h.from_org_unit_id ELSE h.to_org_unit_id END AS unit, \
                CASE WHEN h.on_day > $3 THEN h.from_org_unit ELSE h.to_org_unit END AS name, \
                p.to_org_unit_id AS later_unit, p.to_org_unit AS later_name \
         FROM (SELECT * FROM orders WHERE on_day > $3 \
               ORDER BY on_day DESC, recorded_at DESC, id DESC LIMIT 1) p \
         CROSS JOIN (SELECT * FROM orders WHERE on_day IS NOT NULL \
               ORDER BY on_day > $3, CASE WHEN on_day <= $3 THEN on_day END DESC, \
                 CASE WHEN on_day <= $3 THEN recorded_at END DESC, recorded_at, on_day LIMIT 1) h",
    ))
    .bind(org)
    .bind(employee)
    .bind(on)
    .bind(replaced)
    .fetch_optional(tx.as_mut())
    .await?;
    row.map(|row| {
        let held = (row.try_get("unit")?, row.try_get("name")?);
        Ok((
            held,
            (row.try_get("later_unit")?, row.try_get("later_name")?),
        ))
    })
    .transpose()
}

/// The head an order meets, and whether it is recorded late: then it meets the department of its
/// day. A first placement is none, and says the present department itself.
pub(super) async fn head_met(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    live: &EmployeeForLifecycle,
    transition: &NormalizedEmployeeLifecycleTransition,
    replaced: Option<Uuid>,
) -> Result<(EmployeeForLifecycle, bool), HrError> {
    let mut met = live.clone();
    let on = parse_yyyy_mm_dd(&transition.effective_date)?;
    if !matches!(
        transition.event_type.as_str(),
        "TRANSFER" | "GROUP_TRANSFER"
    ) || transition.unplaced
        || on >= today_kst()
    {
        return Ok((met, false));
    }
    let around = departments_around(tx, org, employee, on, replaced).await?;
    let late = around.is_some();
    if let Some((held, _)) = around {
        (met.org_unit_id, met.org_unit) = held;
    }
    Ok((met, late))
}

impl LifecycleTarget {
    /// The department on the record stays `live`'s.
    ///
    /// # Errors
    /// 409 `assignment_after_move` for another workplace: the order has no end day there, and the
    /// later one's department sits at the present workplace.
    pub(super) fn keep_present(&mut self, live: &EmployeeForLifecycle) -> Result<(), HrError> {
        if self.workplace.is_some() {
            return Err(coded(
                KernelError::conflict(
                    "the employee has a later transfer; withdraw it before moving them to another workplace",
                )
                .with_code("assignment_after_move"),
            ));
        }
        if self.rebind.is_some_and(|unit| unit != live.org_unit_id) {
            let value = live.org_unit.clone();
            self.kept.push(KeptValue {
                field: "org_unit",
                value,
            });
        }
        self.present_org_unit.clone_from(&live.org_unit);
        self.rebind = None;
        Ok(())
    }
}
