// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who may manage whose login: one rule for opening, linking, resetting and blocking it.

use std::collections::BTreeSet;

use console_kernel_core::{BranchId, BranchScope, KernelError, OrgId};
use sqlx::{Postgres, QueryBuilder, Transaction};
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

/// Only accounts `u` (a row with `id`, `org_id` and `employee_id`) the holder of `scope` lists and opens. An employee's
/// account belongs to the branch its person is at home in, since no invite writes a membership any more; the old
/// memberships decide for an employee without a live home branch and for an account of no employee. What ends or
/// replaces a login asks [`manages_account_tx`], which looks at every job of the person.
pub fn push_account_in_scope(builder: &mut QueryBuilder<Postgres>, scope: &BranchScope) {
    let BranchScope::Branches(branches) = scope else {
        builder.push("TRUE");
        return;
    };
    let branches: Vec<Uuid> = branches.iter().map(|id| *id.as_uuid()).collect();
    builder
        .push("COALESCE((SELECT b.id = ANY(")
        .push_bind(branches.clone())
        .push(
            ") FROM employees e JOIN branches b \
               ON b.org_id = e.org_id AND b.id = e.home_branch_id AND b.deactivated_at IS NULL \
             WHERE e.org_id = u.org_id AND e.id = u.employee_id), \
             EXISTS (SELECT 1 FROM user_branches m WHERE m.user_id = u.id AND m.branch_id = ANY(",
        )
        .push_bind(branches)
        .push(")))");
}

/// The home branch of every job the person behind `employee` has, `None` for a job without a live one. A login opens
/// everything of its person, so with two jobs both places count; an ended job counts only when none goes on. Holds the
/// records until the transaction ends, so a transfer waits.
async fn homes_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    employee: Uuid,
) -> Result<Vec<Option<Uuid>>, KernelError> {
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
    Ok(jobs
        .into_iter()
        .filter(|(ended, _)| !(works && *ended))
        .map(|(_, home)| home)
        .collect())
}

/// Every place is known and inside; no place at all is outside.
fn inside(branches: &BTreeSet<BranchId>, places: &[Option<Uuid>]) -> bool {
    !places.is_empty()
        && places
            .iter()
            .all(|place| place.is_some_and(|id| branches.contains(&BranchId::from_uuid(id))))
}

/// Whether the person behind `employee` works only where the caller manages logins. Without a place the person belongs
/// to those who manage the whole company.
///
/// # Errors
/// A query failure.
pub async fn manages_employee_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    scope: &BranchScope,
    employee: Uuid,
) -> Result<bool, KernelError> {
    match scope {
        BranchScope::All => Ok(true),
        BranchScope::Branches(branches) => {
            Ok(inside(branches, &homes_tx(tx, org, employee).await?))
        }
    }
}

/// Whether the caller manages the login `account`: where its person works decides. The branches it is a member of count
/// only for a login without such a place, and one without either needs the whole company.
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
    let row: Option<(Option<Uuid>, Vec<Option<Uuid>>)> = sqlx::query_as(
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
    if let Some(employee) = employee {
        let homes = homes_tx(tx, org, employee).await?;
        if homes.iter().any(Option::is_some) {
            return Ok(inside(branches, &homes));
        }
    }
    Ok(inside(branches, &member_of))
}
