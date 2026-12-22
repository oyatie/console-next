// SPDX-License-Identifier: LicenseRef-Proprietary
//! The Bank grant at a person's place: a grant over their department, workplace, legal entity or
//! the whole tenant reaches them; any other person, or none at all, is out of scope alike.
use console_kernel_core::OrgId;
use console_platform_authz::{
    Principal,
    access::{Domain, Level, action_group},
    cedar_pbac::visible::{EmployeePlacement, load_facts},
};
use sqlx::{Postgres, Transaction, types::Json};
use uuid::Uuid;

use crate::HrError;

/// Whether `principal` holds `bank::<level>` over `employee`'s current place.
pub(crate) async fn bank_level_at(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
    level: Level,
) -> Result<bool, HrError> {
    bank_level_for(
        tx,
        principal.org_id,
        *principal.user_id.as_uuid(),
        employee,
        level,
    )
    .await
}

/// Whether the account `user` holds `bank::<level>` over `employee`'s current place.
pub(crate) async fn bank_level_for(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: Uuid,
    employee: Uuid,
    level: Level,
) -> Result<bool, HrError> {
    let placement: Option<Json<EmployeePlacement>> = sqlx::query_scalar(
        "SELECT jsonb_build_object('org_unit_id',e.org_unit_id,'workplace_id',ea.workplace_id,'legal_entity_id',ea.legal_entity_id) \
         FROM person_employees_current e LEFT JOIN employment_resolved_assignments ea ON ea.org_id=e.org_id AND ea.employee_id=e.id \
         WHERE e.org_id=$1 AND e.id=$2",
    )
    .bind(org.as_uuid())
    .bind(employee)
    .fetch_optional(tx.as_mut())
    .await?;
    let Some(Json(placement)) = placement else {
        return Ok(false);
    };
    let facts = load_facts(tx, org, user)
        .await
        .map_err(HrError::from_kernel)?;
    facts
        .authorize(
            &action_group(Domain::Bank, level),
            placement.node(org, &facts),
        )
        .map_err(|e| HrError::internal(format!("bank grant decision unavailable: {e}")))
}

/// Every active account other than `actor` that might hold a Bank grant: tenant ops, or one with
/// an active grant whose role has a Bank line. A superset [`bank_level_for`] narrows; it never
/// reaches an inactive account, which has no facts to decide on.
pub(crate) async fn bank_candidates(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: Uuid,
) -> Result<Vec<Uuid>, HrError> {
    Ok(sqlx::query_scalar(
        "SELECT u.id FROM users u WHERE u.org_id = $1 AND u.is_active AND u.id <> $2 \
         AND (u.is_tenant_ops OR EXISTS (SELECT 1 FROM access_grants g \
           JOIN access_roles r ON r.org_id = g.org_id AND r.id = g.role_id \
           JOIN access_role_lines l ON l.org_id = r.org_id AND l.role_id = r.id AND l.version = r.version \
           WHERE g.org_id = u.org_id AND g.account_id = u.id AND g.status = 'ACTIVE' \
             AND r.status = 'ACTIVE' AND l.domain = 'bank')) ORDER BY u.id",
    )
    .bind(org.as_uuid())
    .bind(actor)
    .fetch_all(tx.as_mut())
    .await?)
}

/// Whether the account `user` holds Bank edit at `employee`'s place: who may review a confirmation
/// the only holder there made alone.
///
/// # Errors
/// The grant decision or the database failing.
pub async fn bank_editor_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: Uuid,
    employee: Uuid,
) -> Result<bool, HrError> {
    bank_level_for(tx, org, user, employee, Level::Edit).await
}

/// Of `employees`, those at whose place the account `user` holds Bank edit, on one load of its
/// grants: who may review confirmations the only holder there made alone.
///
/// # Errors
/// The grant decision or the database failing.
pub async fn bank_edited_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: Uuid,
    employees: &[Uuid],
) -> Result<Vec<Uuid>, HrError> {
    if employees.is_empty() {
        return Ok(Vec::new());
    }
    let placements: Vec<(Uuid, Json<EmployeePlacement>)> = sqlx::query_as(
        "SELECT e.id, jsonb_build_object('org_unit_id',e.org_unit_id,'workplace_id',ea.workplace_id,'legal_entity_id',ea.legal_entity_id) \
         FROM person_employees_current e LEFT JOIN employment_resolved_assignments ea ON ea.org_id=e.org_id AND ea.employee_id=e.id \
         WHERE e.org_id=$1 AND e.id = ANY($2)",
    )
    .bind(org.as_uuid())
    .bind(employees)
    .fetch_all(tx.as_mut())
    .await?;
    let facts = load_facts(tx, org, user)
        .await
        .map_err(HrError::from_kernel)?;
    let edit = action_group(Domain::Bank, Level::Edit);
    let mut edited = Vec::new();
    for (employee, Json(placement)) in placements {
        if facts
            .authorize(&edit, placement.node(org, &facts))
            .map_err(|e| HrError::internal(format!("bank grant decision unavailable: {e}")))?
        {
            edited.push(employee);
        }
    }
    Ok(edited)
}

/// 403 `out_of_scope`: the same answer for a person outside the grant and for no such person.
pub(crate) fn out_of_scope() -> HrError {
    HrError {
        errors: None,
        status: http::StatusCode::FORBIDDEN,
        code: "out_of_scope",
        message: "this is outside the scope this account holds".to_owned(),
        refusals: None,
    }
}
