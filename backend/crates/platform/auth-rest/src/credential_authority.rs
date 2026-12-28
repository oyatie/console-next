// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::{BranchScope, OrgId, UserId};
use console_platform_authz::access::{
    AccessSlice, load_access_ceiling_subject, load_access_subject, lock_access_subject,
};
use console_platform_authz::{account_reach_tx, hold_person_tx, holds_custom_role_tx};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::RestError;
use crate::util::ensure_managed;

/// Whether `actor` may hand out a code for, or reset, the login `target`: asked behind the locks, before either is done.
pub(crate) async fn require_credential_authority_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    scope: &BranchScope,
    target: Uuid,
) -> Result<OffsetDateTime, RestError> {
    hold_person_tx(tx, org, scope, target)
        .await
        .map_err(RestError::from_kernel)?;
    let actor_id = *actor.as_uuid();
    let mut accounts = [actor_id, target];
    accounts.sort_unstable();
    for account in accounts {
        let active = console_platform_auth::lock_account_tx(tx, org, account)
            .await
            .map_err(console_platform_db::DbError::Sqlx)?;
        if active != Some(true) {
            return Err(RestError::credential_reset_authority_required());
        }
    }
    ensure_managed(
        account_reach_tx(tx, org, scope, target)
            .await
            .map_err(RestError::from_kernel)?,
    )?;
    // The comparison below does not see a custom role of the older kind.
    if !scope.is_all()
        && holds_custom_role_tx(tx, org, target)
            .await
            .map_err(RestError::from_kernel)?
    {
        return Err(RestError::older_role_kind());
    }
    for account in accounts {
        if !lock_access_subject(tx, org, account)
            .await
            .map_err(RestError::from_kernel)?
        {
            return Err(RestError::credential_reset_authority_required());
        }
    }
    let now = console_platform_auth::authentication_time_tx(tx, OffsetDateTime::now_utc())
        .await
        .map_err(console_platform_db::DbError::Sqlx)?;
    let actor_access = load_access_subject(tx, org, actor_id, now)
        .await
        .map_err(RestError::from_kernel)?;
    let target_access = load_access_ceiling_subject(tx, org, target, now)
        .await
        .map_err(RestError::from_kernel)?;
    let authorized = AccessSlice::compile(&actor_access)
        .and_then(|slice| slice.can_grant_subject(&target_access))
        .map_err(|error| {
            tracing::warn!(%error, "credential authority Cedar decision refused");
            error
        })
        .unwrap_or(false);
    if !authorized {
        return Err(RestError::credential_reset_authority_required());
    }
    Ok(now)
}
