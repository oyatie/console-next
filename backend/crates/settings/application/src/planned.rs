// SPDX-License-Identifier: LicenseRef-Proprietary
//! Taking back a change that has not started yet.
use crate::plan::PlannedValue;
use crate::{
    Actor, ChangeError, ChangeFacts, SETTING_CANCEL_AUDIT_ACTION, SettingsStore, unknown_key,
};
use console_kernel_core::{
    AuditAction, AuditEvent, AuditRequestContext, KernelError, Timestamp, TraceContext,
};
use console_settings_domain::{Direction, SettingKey};
use uuid::Uuid;

/// What every audit event of one change shares.
pub(crate) struct Audit {
    pub actor: Actor,
    pub now: Timestamp,
    pub trace: TraceContext,
    pub request: AuditRequestContext,
}

impl Audit {
    pub(crate) fn event(
        &self,
        action: &str,
        row: Uuid,
        before: Option<serde_json::Value>,
        after: Option<serde_json::Value>,
    ) -> Result<AuditEvent, KernelError> {
        Ok(AuditEvent::new(
            Some(self.actor.user),
            AuditAction::new(action)?,
            "tenant_setting_override",
            row.to_string(),
            self.trace.clone(),
            self.now,
        )
        .with_org(self.actor.org)
        .with_request_context(self.request.clone())
        .with_snapshots(before, after))
    }

    /// The row is gone afterwards: its snapshot keeps what had been planned.
    pub(crate) fn cancelled(
        &self,
        key: SettingKey,
        scope_entity_id: Option<Uuid>,
        row: &PlannedValue,
    ) -> Result<AuditEvent, KernelError> {
        let mut before =
            serde_json::to_value(row).map_err(|e| KernelError::internal(e.to_string()))?;
        before["key"] = key.as_str().into();
        before["scope_entity_id"] = serde_json::json!(scope_entity_id);
        self.event(SETTING_CANCEL_AUDIT_ACTION, row.id, Some(before), None)
    }
}

/// Takes back the planned change `id` of `key`. Whoever may change the setting may do so without a
/// signature: what is in force stays in force. The caller has checked that the actor may change
/// settings somewhere: a change that is gone has no place left to ask about.
///
/// # Errors
/// - `setting_unknown_key` (422) for a key the roster does not have;
/// - `setting_planned_gone` (409) once it started or was cancelled;
/// - whatever `authorize_change` refuses with, and store errors as they come.
pub async fn cancel_planned<S, A>(
    store: &mut S,
    mut authorize_change: A,
    actor: Actor,
    (key, id): (&str, Uuid),
    (trace, request): (TraceContext, AuditRequestContext),
) -> Result<Vec<AuditEvent>, ChangeError>
where
    S: SettingsStore + Send,
    A: FnMut(&ChangeFacts) -> Result<(), KernelError> + Send,
{
    let key: SettingKey = key.parse().map_err(|_| unknown_key(key))?;
    let facts = store.facts().await?;
    let row = store.planned(key, id).await?.ok_or_else(planned_gone)?;
    let scope = row.scope_entity_id;
    authorize_change(&ChangeFacts {
        resource_entities: store.rows(key, scope).await?.chain,
        key,
        direction: Direction::Neutral,
        step_up: false,
        scope_entity_id: scope,
        setup: facts.setup,
    })?;
    store.cancel(&[id]).await?;
    let audit = Audit {
        actor,
        now: facts.now,
        trace,
        request,
    };
    Ok(vec![audit.cancelled(key, scope, &row.into())?])
}

/// The refusal of a cancellation that comes too late.
#[must_use]
pub fn planned_gone() -> KernelError {
    KernelError::conflict("the planned change has started or was cancelled")
        .with_code("setting_planned_gone")
}
