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
