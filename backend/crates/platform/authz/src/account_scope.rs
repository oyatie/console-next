// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who may manage whose login: one rule for opening, linking, resetting and blocking it.

use console_kernel_core::{BranchId, BranchScope, KernelError, OrgId};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::access::model::union_branches;
use crate::{Feature, PermissionLevel, Principal, permission_for};

fn db(err: sqlx::Error) -> KernelError {
    KernelError::internal(format!("the place of an account is unavailable: {err}"))
}

/// Where the caller manages logins (`UserManage`): a role over the caller's scope, a tenant role grant over the grant's
/// own scope (company-wide = every account), never the data scope another grant gives (governance-02: a legal-entity HR
/// grant must not hide the roleless accounts a company-wide access management grant manages).
#[must_use]
pub fn account_scope(principal: &Principal) -> BranchScope {
    let by_role = principal
        .roles
        .iter()
        .any(|role| permission_for(*role, Feature::UserManage) == PermissionLevel::Allow);
    let own = if by_role {
        principal.branch_scope.clone()
    } else {
        BranchScope::none()
    };
    principal
        .effective_feature_grants
        .iter()
        .filter(|grant| {
            grant.feature == Feature::UserManage && grant.permission == PermissionLevel::Allow
        })
        .fold(own, |scope, grant| {
            union_branches(&scope, &grant.branch_scope)
        })
}

/// Whether the person behind `employee` works only where the caller manages logins. A login opens everything of its
/// person, so with two jobs both places count; an ended job counts only when none goes on. Without a place the person
/// belongs to those who manage the whole company. Holds the records until the transaction ends, so a transfer waits.
///
/// # Errors
/// A query failure.
pub async fn manages_employee_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    scope: &BranchScope,
    employee: Uuid,
) -> Result<bool, KernelError> {
    let BranchScope::Branches(branches) = scope else {
        return Ok(true);
    };
    let jobs: Vec<(bool, Option<Uuid>)> = sqlx::query_as(
        "SELECT e.employment_status = 'EXITED', b.id
           FROM employees e LEFT JOIN branches b ON b.org_id = e.org_id AND b.id = e.home_branch_id AND b.deactivated_at IS NULL
          WHERE e.org_id = $1 AND e.merged_into_employee_id IS NULL AND e.employment_status <> 'VOIDED'
            AND (e.id = $2 OR e.id IN (
              SELECT other.employee_id FROM employee_person_bindings own
                JOIN employee_person_bindings other ON other.org_id = own.org_id AND other.person_id = own.person_id
               WHERE own.org_id = $1 AND own.employee_id = $2))
          ORDER BY e.id FOR SHARE OF e",
    )
    .bind(org.as_uuid())
    .bind(employee)
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;
    let works = jobs.iter().any(|(ended, _)| !ended);
    let mut places = jobs
        .iter()
        .filter(|(ended, _)| !(works && *ended))
        .map(|(_, place)| *place)
        .peekable();
    Ok(places.peek().is_some()
        && places.all(|place| place.is_some_and(|id| branches.contains(&BranchId::from_uuid(id)))))
}

/// Whether the caller manages the login `account`: where its person works, and every branch it is a member of. A login
/// that belongs to nobody and to no branch needs the whole company.
///
/// # Errors
/// A query failure.
pub async fn manages_account_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    scope: &BranchScope,
    account: Uuid,
) -> Result<bool, KernelError> {
    let BranchScope::Branches(branches) = scope else {
        return Ok(true);
    };
    let row: Option<(Option<Uuid>, Vec<Uuid>)> = sqlx::query_as(
        "SELECT u.employee_id, ARRAY(SELECT m.branch_id FROM user_branches m WHERE m.org_id = u.org_id AND m.user_id = u.id)
           FROM users u WHERE u.org_id = $1 AND u.id = $2",
    )
    .bind(org.as_uuid())
    .bind(account)
    .fetch_optional(tx.as_mut())
    .await
    .map_err(db)?;
    let Some((employee, member_of)) = row else {
        return Ok(false);
    };
    let members = member_of
        .iter()
        .all(|id| branches.contains(&BranchId::from_uuid(*id)));
    match employee {
        Some(employee) => Ok(members && manages_employee_tx(tx, org, scope, employee).await?),
        None => Ok(members && !member_of.is_empty()),
    }
}
