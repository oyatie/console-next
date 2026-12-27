// SPDX-License-Identifier: LicenseRef-Proprietary
//! Payroll-linked attendance uses live Cedar authority in the write transaction.
use console_hr_adapter_postgres::HrError;
use console_kernel_core::{KernelError, OrgId, UserId};
use console_platform_authz::{
    Feature,
    access::{NodeKind, NodeRef},
    cedar_pbac::visible::load_facts,
};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

/// Imports can touch any employee and retain tenant-wide admission.
pub(super) async fn require(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
) -> Result<(), HrError> {
    let facts = load_facts(tx, org, *actor.as_uuid())
        .await
        .map_err(HrError::from_kernel)?;
    let tenant = NodeRef {
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    };
    if facts
        .authorize(Feature::AttendanceExceptionManage.as_str(), tenant)
        .map_err(|e| HrError::internal(format!("attendance access unavailable: {e}")))?
    {
        Ok(())
    } else {
        Err(refused())
    }
}

fn refused() -> HrError {
    HrError::from_kernel(
        KernelError::forbidden("attendance write authority is required")
            .with_code("attendance.refuse.missing_grant"),
    )
}

/// The employee this login stands for. Being employed is all it takes to record one's own time.
pub(super) async fn linked_employee(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
) -> Result<super::LinkedEmployee, HrError> {
    let sql = r#"
        SELECT u.employee_id, e.name AS employee_name, e.employment_status
        FROM users u
        LEFT JOIN person_employees_current e
          ON e.id = u.employee_id
         AND e.org_id = u.org_id
        WHERE u.id = $1
          AND u.org_id = $2
        FOR UPDATE OF u
        "#;
    let row = sqlx::query(sql)
        .bind(*actor.as_uuid())
        .bind(*org.as_uuid())
        .fetch_optional(tx.as_mut())
        .await?
        .ok_or_else(|| {
            HrError::from_kernel(KernelError::forbidden("linked employee account required"))
        })?;

    let employee_id = row
        .try_get::<Option<Uuid>, _>("employee_id")?
        .ok_or_else(|| {
            HrError::from_kernel(KernelError::forbidden("linked employee account required"))
        })?;
    let display_name = row
        .try_get::<Option<String>, _>("employee_name")?
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            HrError::from_kernel(KernelError::forbidden("linked employee record required"))
        })?;

    if row
        .try_get::<Option<String>, _>("employment_status")?
        .as_deref()
        != Some("ACTIVE")
    {
        return Err(HrError::from_kernel(
            KernelError::forbidden("the linked employee is not at work here")
                .with_code("attendance.refuse.not_employed"),
        ));
    }
    Ok(super::LinkedEmployee {
        employee_id,
        display_name,
    })
}
