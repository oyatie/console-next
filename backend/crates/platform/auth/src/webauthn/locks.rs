// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::OrgId;
use uuid::Uuid;
use webauthn_rs::prelude::PublicKeyCredential;

use super::{invalid_ceremony, resolve_credential_org, serialize_to_string};
use crate::AuthError;

// Resolve without child locks, then freeze the exact Account. The verifier
// rereads this key identity after the wait; a replacement cannot change subject.
pub(super) async fn lock_assertion_account_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    credential: &PublicKeyCredential,
) -> Result<(Uuid, Uuid, Uuid), AuthError> {
    match lock_assertion_login_tx(tx, credential).await? {
        (locator, crate::Login::Open) => Ok(locator),
        _ => Err(invalid_ceremony()),
    }
}

pub(super) async fn lock_assertion_login_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    credential: &PublicKeyCredential,
) -> Result<((Uuid, Uuid, Uuid), crate::Login), AuthError> {
    let id = serialize_to_string(&credential.raw_id, "authentication credential id")?;
    let org = resolve_credential_org(tx, &id)
        .await?
        .ok_or_else(invalid_ceremony)?;
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(org.to_string())
        .execute(tx.as_mut())
        .await?;
    let (key, user): (Uuid, Uuid) = sqlx::query_as(
        "SELECT id, user_id FROM auth_webauthn_credentials WHERE credential_id = $1 AND org_id = $2")
        .bind(id).bind(org).fetch_optional(tx.as_mut()).await?.ok_or_else(invalid_ceremony)?;
    let login = crate::lock_login_tx(tx, OrgId::from_uuid(org), user)
        .await?
        .ok_or_else(invalid_ceremony)?;
    Ok(((org, key, user), login))
}
