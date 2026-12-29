// SPDX-License-Identifier: LicenseRef-Proprietary
//! A person's own days are for somebody else to record. Where nobody else may, the person records
//! them, and each such write leaves a row in the audit that asks for a review.

use std::collections::HashSet;

use console_attendance_application::CallerScope;
use console_kernel_core::{AuditEvent, OrgId};
use console_platform_authz::Feature;
use console_platform_authz::access::{NodeKind, NodeRef};
use console_platform_authz::cedar_pbac::visible::load_facts;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::roster::{Member, own_employee};
use crate::schedule::{ScheduleStoreError, audit};

/// The active accounts of other people that hold attendance somewhere, whoever holds every right
/// first. An account can outlive the employment of its person, who then records nothing.
const OTHERS: &str = "SELECT u.id FROM users u \
     LEFT JOIN employees e ON e.org_id = u.org_id AND e.id = u.employee_id \
     WHERE u.org_id = $1 AND u.is_active AND u.id <> $2 \
       AND NOT EXISTS (SELECT 1 FROM users me WHERE me.org_id = $1 AND me.id = $2 AND me.person_id = u.person_id) \
       AND (e.id IS NULL OR entity_employment_status_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) \
            NOT IN ('EXITED', 'VOIDED')) \
       AND (u.is_tenant_ops OR EXISTS (SELECT 1 FROM access_grants g \
            JOIN access_role_lines l ON l.org_id = g.org_id AND l.role_id = g.role_id \
             AND l.domain = 'attendance' AND 'edit' = ANY(l.levels) \
            WHERE g.org_id = u.org_id AND g.account_id = u.id AND g.status = 'ACTIVE')) \
     ORDER BY u.is_tenant_ops DESC, u.id";

/// Whether nobody but the caller may record the caller's own days, wherever they are placed on them.
/// Without a row of their own there is nothing to record.
pub(crate) async fn records_alone(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    own: Option<&Member>,
    days: impl IntoIterator<Item = Date>,
) -> Result<bool, ScheduleStoreError> {
    let places = days.into_iter().filter_map(|day| own?.on(day));
    let places: HashSet<_> = places.map(|p| (p.workplace_id, p.unit)).collect();
    if places.is_empty() {
        return Ok(false);
    }
    const UNAVAILABLE: ScheduleStoreError =
        ScheduleStoreError::Corrupt("list of who may record days");
    let org = OrgId::from_uuid(caller.org_id);
    let write = Feature::AttendanceExceptionManage.as_str();
    let others: Vec<Uuid> = sqlx::query_scalar(OTHERS)
        .bind(caller.org_id)
        .bind(caller.user_id)
        .fetch_all(tx.as_mut())
        .await?;
    for account in others {
        let facts = load_facts(tx, org, account)
            .await
            .map_err(|_| UNAVAILABLE)?;
        let departments = facts
            .permitted_department_placements(write)
            .map_err(|_| UNAVAILABLE)?;
        for (workplace, unit) in &places {
            let node = match workplace {
                Some(id) => NodeRef {
                    kind: NodeKind::Workplace,
                    id: *id,
                },
                None => NodeRef {
                    kind: NodeKind::Tenant,
                    id: caller.org_id,
                },
            };
            if facts.authorize(write, node).map_err(|_| UNAVAILABLE)?
                || unit
                    .zip(*workplace)
                    .is_some_and(|at| departments.contains(&at))
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// The audit row of a write that holds days of the caller's own, for somebody to review.
pub(crate) async fn recorded_alone(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    batch: Option<Uuid>,
    days: &[(Uuid, Date)],
) -> Result<Option<AuditEvent>, ScheduleStoreError> {
    let Some(own) = own_employee(tx, caller.user_id).await? else {
        return Ok(None);
    };
    let days = days.iter().filter(|(who, _)| *who == own);
    let days: Vec<_> = days.map(|(_, date)| date.to_string()).collect();
    if days.is_empty() {
        return Ok(None);
    }
    audit(
        caller,
        "authz.own_record.break_glass",
        "employee",
        own,
        json!({"employee_id": own, "feature": Feature::AttendanceExceptionManage.as_str(), "batch_id": batch,
            "work_dates": days, "other_eligible_holders": 0, "review_required": true}),
    )
    .map(Some)
}
