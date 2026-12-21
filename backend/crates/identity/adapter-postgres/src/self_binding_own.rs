// SPDX-License-Identifier: LicenseRef-Proprietary
//! A sole operator's own new person record, created and bound in one command: the passkey
//! binds the name before the record exists, so a cancelled ceremony leaves nothing behind.
use crate::{PgOrgError, PgOrgStore, account_link_solo};
use console_kernel_core::{KernelError, OrgId, UserId};
use console_platform_auth::{
    MobilePasskeyStepUpBinding, MobilePasskeyStepUpEnvelope, MobileStepUpActionKind, PasskeyService,
};
use console_platform_db::with_org_conn;
use console_platform_request_context::current_org;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

async fn refuse_unless_solo_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
) -> Result<(), PgOrgError> {
    if account_link_solo::eligibility_in_tx(tx, org, actor, actor).await? {
        return Ok(());
    }
    Err(
        KernelError::forbidden("Self-binding is available only to an unlinked sole operator")
            .with_code("account_link.refuse.solo_ineligible")
            .into(),
    )
}

async fn binding_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    name: &str,
) -> Result<MobilePasskeyStepUpBinding, PgOrgError> {
    let payload = json!({"command":"account_link.create_own_record","org_id":org,"account_id":actor,"name":name});
    let hash: String =
        sqlx::query_scalar("SELECT governed_exception_fingerprint($1,'{}'::daterange[])")
            .bind(payload)
            .fetch_one(tx.as_mut())
            .await?;
    Ok(MobilePasskeyStepUpBinding::bound(
        MobileStepUpActionKind::ExceptionDecide,
        *actor.as_uuid(),
        hash,
    ))
}

impl PgOrgStore {
    /// Whether the caller may create and bind their own person record. Writes nothing.
    /// # Errors
    /// `account_link.refuse.solo_ineligible` for anyone but an unlinked sole operator.
    pub async fn own_record_offer(&self, actor: UserId) -> Result<(), PgOrgError> {
        let org = current_org().map_err(KernelError::from)?;
        with_org_conn(&self.pool, org, move |tx| {
            Box::pin(refuse_unless_solo_in_tx(tx, org, actor))
        })
        .await
    }

    /// The passkey binding for creating `name` as the caller's own record. Writes nothing.
    /// # Errors
    /// As [`Self::own_record_offer`].
    pub async fn prepare_own_record(
        &self,
        actor: UserId,
        name: String,
    ) -> Result<MobilePasskeyStepUpBinding, PgOrgError> {
        let org = current_org().map_err(KernelError::from)?;
        with_org_conn(&self.pool, org, move |tx| {
            Box::pin(async move {
                refuse_unless_solo_in_tx(tx, org, actor).await?;
                binding_in_tx(tx, org, actor, &name).await
            })
        })
        .await
    }
}

/// Admits the create-and-bind command in the caller's transaction, before it writes anything
/// of its own: the caller must be an unlinked sole operator, and the passkey must be bound to
/// this name. Returns the recorded assertion, which [`crate::self_binding::bind_in_tx`] takes.
/// # Errors
/// `account_link.refuse.solo_ineligible`, or `step_up_failed` for any other binding.
pub async fn admit_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    name: &str,
    step_up: MobilePasskeyStepUpEnvelope,
    passkeys: &PasskeyService,
) -> Result<Uuid, PgOrgError> {
    refuse_unless_solo_in_tx(tx, org, actor).await?;
    let binding = binding_in_tx(tx, org, actor, name).await?;
    crate::self_binding::verify_in_tx(tx, passkeys, step_up, actor, &binding).await
}
