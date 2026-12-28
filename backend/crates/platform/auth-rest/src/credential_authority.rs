// SPDX-License-Identifier: LicenseRef-Proprietary
use std::str::FromStr as _;

use console_platform_authz::access::{
    AccessSlice, load_access_ceiling_subject, load_access_subject, lock_access_subject,
};
use console_platform_authz::{
    Action, Feature, Principal, account_reach_tx, account_scope, authorize_org_wide,
    custom_role_features_tx, hold_person_tx,
};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::RestError;
use crate::util::ensure_managed;

/// Whether the caller may hand out a code for, or reset, the login `target`: asked behind the locks, before either is done.
pub(crate) async fn require_credential_authority_tx(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    target: Uuid,
) -> Result<OffsetDateTime, RestError> {
    let (org, scope) = (principal.org_id, account_scope(principal));
    hold_person_tx(tx, org, &scope, target)
        .await
        .map_err(RestError::from_kernel)?;
    let actor_id = *principal.user_id.as_uuid();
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
        account_reach_tx(tx, org, &scope, target)
            .await
            .map_err(RestError::from_kernel)?,
    )?;
    // The comparison of grants below does not see a custom role of the older kind.
    let older = custom_role_features_tx(tx, org, target)
        .await
        .map_err(RestError::from_kernel)?;
    if !older.is_empty() && !scope.is_all() {
        return Err(RestError::older_role_kind());
    }
    let holds = |key: &String| {
        Feature::from_str(key)
            .is_ok_and(|feature| authorize_org_wide(principal, Action::new(feature)).is_ok())
    };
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
    if !authorized || !(actor_access.is_ops || older.iter().all(holds)) {
        return Err(RestError::credential_reset_authority_required());
    }
    Ok(now)
}
