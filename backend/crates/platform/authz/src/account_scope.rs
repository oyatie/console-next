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

/// The records of the person behind employee `$employee` in company `$org`, both SQL expressions.
macro_rules! person_jobs {
    ($org:literal, $employee:literal) => {
        concat!(
            "SELECT ", $employee, " AS id UNION SELECT other.employee_id FROM employee_person_bindings own
               JOIN employee_person_bindings other ON other.org_id = own.org_id AND other.person_id = own.person_id
              WHERE own.org_id = ", $org, " AND own.employee_id = ", $employee
        )
    };
}

/// The home branch of every job the person has, NULL for one without a live home. A login opens everything of its
/// person, so with two jobs both places count; an ended job counts only when none goes on.
macro_rules! person_places {
    ($org:literal, $employee:literal) => {
        concat!(
            "ARRAY(SELECT home FROM (
               SELECT b.id AS home, e.employment_status = 'EXITED' AS ended, bool_and(e.employment_status = 'EXITED') OVER () AS all_ended
                 FROM (", person_jobs!($org, $employee), ") jobs
                 JOIN employees e ON e.org_id = ", $org, " AND e.id = jobs.id
                 LEFT JOIN branches b ON b.org_id = e.org_id AND b.id = e.home_branch_id AND b.deactivated_at IS NULL
                WHERE e.merged_into_employee_id IS NULL AND e.employment_status <> 'VOIDED') job
              WHERE all_ended OR NOT ended)"
        )
    };
}

/// The places that say who manages the login, for a query over `users u`: where its person works; the old memberships
/// only without such a place.
macro_rules! account_places {
    () => {
        concat!(
            "(SELECT CASE WHEN array_remove(work.places, NULL) <> '{}' THEN work.places
                     ELSE ARRAY(SELECT m.branch_id FROM user_branches m WHERE m.org_id = u.org_id AND m.user_id = u.id) END
                FROM (SELECT ", person_places!("u.org_id", "u.employee_id"), " AS places) work)"
        )
    };
}

/// Only logins `u` (rows of `users u`) the holder of `scope` sees and opens: at least one of the places is theirs.
pub fn push_account_in_scope(builder: &mut QueryBuilder<Postgres>, scope: &BranchScope) {
    let BranchScope::Branches(branches) = scope else {
        builder.push("TRUE");
        return;
    };
    builder
        .push(concat!(account_places!(), " && "))
        .push_bind(ids(branches));
}

/// How far the caller's management of logins reaches to one login.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountReach {
    /// Unknown, or everything it opens lies elsewhere: the answer must not say which.
    Outside,
    /// It also opens a place the caller does not manage: to be seen, not to be acted on.
    Shared,
    Managed,
}

fn reach(branches: &BTreeSet<BranchId>, places: &[Option<Uuid>]) -> AccountReach {
    let inside = places
        .iter()
        .filter(|place| place.is_some_and(|id| branches.contains(&BranchId::from_uuid(id))))
        .count();
    match inside {
        0 => AccountReach::Outside,
        all if all == places.len() => AccountReach::Managed,
        _ => AccountReach::Shared,
    }
}

/// How far the caller would reach to a login of the person behind `employee`, whether there is one or not. Without a
/// place the person belongs to those who manage the whole company.
///
/// # Errors
/// A query failure.
pub async fn employee_reach_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    scope: &BranchScope,
    employee: Uuid,
) -> Result<AccountReach, KernelError> {
    let BranchScope::Branches(branches) = scope else {
        return Ok(AccountReach::Managed);
    };
    let places: Vec<Option<Uuid>> =
        sqlx::query_scalar(concat!("SELECT ", person_places!("$1", "$2::uuid")))
            .bind(org.as_uuid())
            .bind(employee)
            .fetch_one(tx.as_mut())
            .await
            .map_err(db)?;
    Ok(reach(branches, &places))
}

/// How far the caller reaches to the login `account`. Where its person works decides, the old memberships only without
/// such a place. The whole company reaches every login; a login without a place is reached by nobody else.
///
/// # Errors
/// A query failure.
pub async fn account_reach_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    scope: &BranchScope,
    account: Uuid,
) -> Result<AccountReach, KernelError> {
    let BranchScope::Branches(branches) = scope else {
        return Ok(AccountReach::Managed);
    };
    let places: Option<Vec<Option<Uuid>>> = sqlx::query_scalar(concat!(
        "SELECT ",
        account_places!(),
        " FROM users u WHERE u.org_id = $1 AND u.id = $2"
    ))
    .bind(org.as_uuid())
    .bind(account)
    .fetch_optional(tx.as_mut())
    .await
    .map_err(db)?;
    Ok(reach(branches, &places.unwrap_or_default()))
}

/// Whether the caller may end or replace the login: all of its places are theirs.
///
/// # Errors
/// A query failure.
pub async fn manages_account_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    scope: &BranchScope,
    account: Uuid,
) -> Result<bool, KernelError> {
    Ok(account_reach_tx(tx, org, scope, account).await? == AccountReach::Managed)
}

/// Holds the records of the person behind `account` until the transaction ends, so that a transfer waits. Call it
/// before the account is locked, the order every writer keeps, and ask [`manages_account_tx`] after. The whole company
/// has no place to lose, so it waits for nobody.
///
/// # Errors
/// A query failure.
pub async fn hold_person_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    scope: &BranchScope,
    account: Uuid,
) -> Result<(), KernelError> {
    if scope.is_all() {
        return Ok(());
    }
    sqlx::query(concat!(
        "SELECT 1 FROM employees e WHERE e.org_id = $1 AND e.id IN (
           SELECT jobs.id FROM users u, LATERAL (",
        person_jobs!("u.org_id", "u.employee_id"),
        ") jobs WHERE u.org_id = $1 AND u.id = $2) ORDER BY e.id FOR SHARE OF e"
    ))
    .bind(org.as_uuid())
    .bind(account)
    .execute(tx.as_mut())
    .await
    .map_err(db)?;
    Ok(())
}

fn ids(branches: &BTreeSet<BranchId>) -> Vec<Uuid> {
    branches.iter().map(|branch| *branch.as_uuid()).collect()
}
