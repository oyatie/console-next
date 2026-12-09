// SPDX-License-Identifier: LicenseRef-Proprietary
//! Canonical 3-arm effective branch-scoped close-holder resolver matching
//! `request-context/src/access.rs` 1:1, plus same-human exclusion via
//! `public.console_decision_people`.

use std::collections::BTreeSet;
use std::str::FromStr;

use console_kernel_core::{BranchId, ErrorKind, OrgId, UserId};
use console_platform_authz::access::{load_access_subject, project, union_branches};
use console_platform_authz::{
    EffectiveFeatureGrant, Feature, PermissionLevel, Role, resolve_branch_scope_in_tx,
    resolve_effective_feature_grants_in_tx,
};
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::AttendanceStoreError;

const CANDIDATE_HOLDERS_SQL: &str = "
SELECT u.id
FROM users u
WHERE u.org_id = $1
  AND u.id <> $2
  AND u.is_active = true
  AND NOT u.is_tenant_ops
  AND (
      u.roles && ARRAY['SUPER_ADMIN', 'EXECUTIVE']::text[]
      OR (
          $3::uuid IS NOT NULL
          AND u.roles && ARRAY['ADMIN']::text[]
          AND EXISTS (
              SELECT 1 FROM user_branches ub
              WHERE ub.org_id = u.org_id AND ub.user_id = u.id AND ub.branch_id = $3
          )
      )
      OR EXISTS (
          SELECT 1
          FROM user_role_assignments ura
          JOIN policy_roles pr
            ON pr.org_id = ura.org_id AND pr.id = ura.role_id
           AND pr.status = 'ACTIVE' AND NOT pr.is_system
          JOIN policy_role_permissions prp
            ON prp.org_id = pr.org_id AND prp.role_id = pr.id
           AND prp.feature_key = 'period_lock_manage'
           AND prp.permission_level = 'allow'
          WHERE ura.org_id = u.org_id AND ura.user_id = u.id
      )
      OR EXISTS (
          SELECT 1
          FROM access_grants g
          JOIN access_roles r
            ON r.org_id = g.org_id AND r.id = g.role_id AND r.status = 'ACTIVE'
          JOIN access_role_lines l
            ON l.org_id = r.org_id AND l.role_id = r.id AND l.version = r.version
           AND l.domain = 'exceptions' AND 'edit' = ANY(l.levels)
          WHERE g.org_id = u.org_id
            AND g.account_id = u.id
            AND g.status = 'ACTIVE'
            AND g.include_descendants = true
            AND g.valid_from <= clock_timestamp()
            AND (g.valid_to IS NULL OR clock_timestamp() < g.valid_to)
      )
  )
ORDER BY u.id";

const CANDIDATE_HOLDERS_LOCKED_SQL: &str = "
SELECT u.id
FROM users u
WHERE u.org_id = $1
  AND u.id <> $2
  AND u.is_active = true
  AND NOT u.is_tenant_ops
  AND (
      u.roles && ARRAY['SUPER_ADMIN', 'EXECUTIVE']::text[]
      OR (
          $3::uuid IS NOT NULL
          AND u.roles && ARRAY['ADMIN']::text[]
          AND EXISTS (
              SELECT 1 FROM user_branches ub
              WHERE ub.org_id = u.org_id AND ub.user_id = u.id AND ub.branch_id = $3
          )
      )
      OR EXISTS (
          SELECT 1
          FROM user_role_assignments ura
          JOIN policy_roles pr
            ON pr.org_id = ura.org_id AND pr.id = ura.role_id
           AND pr.status = 'ACTIVE' AND NOT pr.is_system
          JOIN policy_role_permissions prp
            ON prp.org_id = pr.org_id AND prp.role_id = pr.id
           AND prp.feature_key = 'period_lock_manage'
           AND prp.permission_level = 'allow'
          WHERE ura.org_id = u.org_id AND ura.user_id = u.id
      )
      OR EXISTS (
          SELECT 1
          FROM access_grants g
          JOIN access_roles r
            ON r.org_id = g.org_id AND r.id = g.role_id AND r.status = 'ACTIVE'
          JOIN access_role_lines l
            ON l.org_id = r.org_id AND l.role_id = r.id AND l.version = r.version
           AND l.domain = 'exceptions' AND 'edit' = ANY(l.levels)
          WHERE g.org_id = u.org_id
            AND g.account_id = u.id
            AND g.status = 'ACTIVE'
            AND g.include_descendants = true
            AND g.valid_from <= clock_timestamp()
            AND (g.valid_to IS NULL OR clock_timestamp() < g.valid_to)
      )
  )
ORDER BY u.id
FOR SHARE OF u";

fn grant_covers_target(grant: &EffectiveFeatureGrant, target_branch: Option<Uuid>) -> bool {
    let EffectiveFeatureGrant {
        feature,
        permission,
        branch_scope: scope,
    } = grant;
    if *feature != Feature::PeriodLockManage || *permission != PermissionLevel::Allow {
        return false;
    }
    match target_branch {
        None => scope.is_all(),
        Some(branch_id) => scope.allows(BranchId::from_uuid(branch_id)),
    }
}

pub(crate) async fn is_same_human_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    first_user_id: Uuid,
    second_user_id: Uuid,
) -> Result<bool, AttendanceStoreError> {
    if first_user_id == second_user_id {
        return Ok(true);
    }
    let same: bool = sqlx::query_scalar(
        "SELECT COALESCE(maker_person = checker_person, false)
         FROM public.console_decision_people($1, $2, $3)",
    )
    .bind(org_id)
    .bind(first_user_id)
    .bind(second_user_id)
    .fetch_one(tx.as_mut())
    .await?;
    Ok(same)
}

/// Evaluates whether `user_id` is an active, non-ops account holding effective
/// `Feature::PeriodLockManage` (`PermissionLevel::Allow`) covering `target_branch`
/// (`None` = org-wide, `Some(b)` = branch `b`) across all 3 authorization arms.
pub(crate) async fn user_holds_close_authority_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    user_id: Uuid,
    target_branch: Option<Uuid>,
    lock_rows: bool,
) -> Result<bool, AttendanceStoreError> {
    let user_sql = if lock_rows {
        "SELECT is_active, is_tenant_ops, roles
         FROM users
         WHERE org_id = $1 AND id = $2
         FOR SHARE"
    } else {
        "SELECT is_active, is_tenant_ops, roles
         FROM users
         WHERE org_id = $1 AND id = $2"
    };
    let Some(row) = sqlx::query(user_sql)
        .bind(org_id)
        .bind(user_id)
        .fetch_optional(tx.as_mut())
        .await?
    else {
        return Ok(false);
    };
    let is_active: bool = row.try_get("is_active")?;
    let is_tenant_ops: bool = row.try_get("is_tenant_ops")?;
    if !is_active || is_tenant_ops {
        return Ok(false);
    }
    let raw_roles: Vec<String> = row.try_get("roles")?;
    let roles: Vec<Role> = raw_roles
        .iter()
        .filter_map(|raw| Role::from_str(raw).ok())
        .collect();

    // Arm 1: built-in system roles.
    if roles
        .iter()
        .any(|role| matches!(role, Role::SuperAdmin | Role::Executive))
    {
        return Ok(true);
    }
    if let Some(branch_id) = target_branch
        && roles.contains(&Role::Admin)
    {
        let has_branch: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                SELECT 1 FROM user_branches
                WHERE org_id = $1 AND user_id = $2 AND branch_id = $3
            )",
        )
        .bind(org_id)
        .bind(user_id)
        .bind(branch_id)
        .fetch_one(tx.as_mut())
        .await?;
        if has_branch {
            return Ok(true);
        }
    }

    let org = OrgId::from_uuid(org_id);
    let uid = UserId::from_uuid(user_id);

    // Arm 3: pilot access model grants (also widens effective branches for Arm 2,
    // matching request-context/src/access.rs 1:1).
    if lock_rows {
        sqlx::query(
            "SELECT g.id
             FROM access_grants g
             JOIN access_roles r ON r.org_id = g.org_id AND r.id = g.role_id
             WHERE g.org_id = $1
               AND g.account_id = $2
               AND g.status = 'ACTIVE'
               AND g.include_descendants = true
               AND (g.valid_to IS NULL OR clock_timestamp() < g.valid_to)
             ORDER BY g.id
             FOR SHARE OF g, r",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_all(tx.as_mut())
        .await?;
    }
    let now = OffsetDateTime::now_utc();
    let subject = load_access_subject(tx, org, user_id, now)
        .await
        .map_err(|err| AttendanceStoreError::AuthzUnavailable(err.message))?;
    let projection = project(&subject);
    if projection
        .grants
        .iter()
        .any(|grant| grant_covers_target(grant, target_branch))
    {
        return Ok(true);
    }

    // Arm 2: custom policy_roles (ACTIVE, non-system, permission_level = 'allow').
    if lock_rows {
        sqlx::query(
            "SELECT ura.id
             FROM user_role_assignments ura
             JOIN policy_roles pr
               ON pr.org_id = ura.org_id AND pr.id = ura.role_id
              AND pr.status = 'ACTIVE' AND NOT pr.is_system
             WHERE ura.org_id = $1 AND ura.user_id = $2
             ORDER BY ura.id
             FOR SHARE OF ura",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_all(tx.as_mut())
        .await?;
    }
    let live_branches = resolve_branch_scope_in_tx(tx, uid, &roles)
        .await
        .map_err(|err| AttendanceStoreError::AuthzUnavailable(err.message))?;
    let effective_branches = union_branches(&live_branches, &projection.branches);
    let custom_grants =
        match resolve_effective_feature_grants_in_tx(tx, org, uid, &effective_branches).await {
            Ok(grants) => grants,
            Err(err) if err.kind == ErrorKind::Conflict => return Ok(false),
            Err(err) => return Err(AttendanceStoreError::AuthzUnavailable(err.message)),
        };
    Ok(custom_grants
        .iter()
        .any(|grant| grant_covers_target(grant, target_branch)))
}

/// Resolves all distinct-human, active, non-ops close-holders other than
/// `actor_user_id` who hold effective `Feature::PeriodLockManage` (`Allow`)
/// covering `target_branch`.
pub(crate) async fn resolve_authorized_close_holders_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    actor_user_id: Uuid,
    target_branch: Option<Uuid>,
    lock_rows: bool,
) -> Result<BTreeSet<Uuid>, AttendanceStoreError> {
    let sql = if lock_rows {
        CANDIDATE_HOLDERS_LOCKED_SQL
    } else {
        CANDIDATE_HOLDERS_SQL
    };
    let candidates: Vec<Uuid> = sqlx::query_scalar(sql)
        .bind(org_id)
        .bind(actor_user_id)
        .bind(target_branch)
        .fetch_all(tx.as_mut())
        .await?;

    let mut holders = BTreeSet::new();
    for candidate_id in candidates {
        if is_same_human_in_tx(tx, org_id, actor_user_id, candidate_id).await? {
            continue;
        }
        if user_holds_close_authority_in_tx(tx, org_id, candidate_id, target_branch, lock_rows)
            .await?
        {
            holders.insert(candidate_id);
        }
    }
    Ok(holders)
}
