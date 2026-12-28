//! Settings registry use cases (BW-00, decisions D0.3).
//!
//! One use case, [`change_setting`]: load the facts the change rules need
//! from the store, run the domain check, let the caller's authorizer decide
//! who may (Cedar, with the change direction as a fact), insert the row and
//! return the audit event. Reads (resolved values, history) make no decision,
//! so they are facade queries on the adapter, not use cases (ADR-002 §6).
//!
//! Layer: application. Depends on the settings domain and the kernel; no IO.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod plan;
pub mod planned;
pub mod reason_codes;
pub use plan::{ChangeError, ScopeImpact, SettingChangePlan, plan_setting};
pub use planned::cancel_planned;

use console_kernel_core::{
    AuditEvent, AuditRequestContext, KernelError, OrgId, SettingVersionId, Timestamp, TraceContext,
    UserId,
};
use console_settings_domain::code_lists::ValidReason;
use console_settings_domain::{Direction, OverrideRow, ScopeCeiling, SettingKey, SettingValue};
use serde::Serialize;
use std::future::Future;
use uuid::Uuid;

/// The audit action recorded for every accepted change.
pub const SETTING_CHANGE_AUDIT_ACTION: &str = "settings.override_insert";
/// The audit action recorded for a planned change that is taken back before it starts.
pub const SETTING_CANCEL_AUDIT_ACTION: &str = "settings.override_cancel";

/// Facts read from the database's clock after write serialization, so a
/// waiting writer checks versions that became effective while it waited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoreFacts {
    pub now: Timestamp,
    /// D0.3 onboarding: setup, or no employees and no applied payroll run.
    pub onboarding: bool,
    /// The tenant is in setup (before go-live): a loosening needs no step-up.
    pub setup: bool,
}

/// A row to insert. `now` is [`StoreFacts::now`], used only to report the
/// earliest allowed time if the trigger refuses a loosening.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewOverride {
    pub key: SettingKey,
    pub scope_entity_id: Option<Uuid>,
    pub value: SettingValue,
    pub effective_from: Timestamp,
    pub set_by: UserId,
    pub reason_code: String,
    pub reason_note: Option<String>,
    pub step_up_assertion_id: Option<Uuid>,
    pub now: Timestamp,
}

/// What the trigger recorded for the inserted row (it is the authority).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InsertedOverride {
    pub id: Uuid,
    pub direction: Direction,
    pub onboarding_exempt: bool,
}

/// Where a change applies: the layer it is written at, its scopes from the most specific one up,
/// and every row of the key at those scopes or tenant-wide.
#[derive(Debug, Clone)]
pub struct ScopedRows {
    pub layer: ScopeCeiling,
    pub chain: Vec<Uuid>,
    pub rows: Vec<OverrideRow>,
}

/// The output port, implemented once on the adapter's transaction wrapper.
pub trait SettingsStore {
    fn facts(&mut self) -> impl Future<Output = Result<StoreFacts, KernelError>> + Send;

    fn validate_reason(
        &mut self,
        code: &str,
        note: Option<&str>,
    ) -> impl Future<Output = Result<ValidReason, KernelError>> + Send;

    /// Verifies the passkey signature sent with the change for exactly this key, value and scope,
    /// and records it in the change's own transaction. `None` when none was sent.
    fn record_step_up(
        &mut self,
        actor: Actor,
        scope_entity_id: Option<Uuid>,
        key: SettingKey,
        value: &SettingValue,
    ) -> impl Future<Output = Result<Option<Uuid>, KernelError>> + Send;

    fn rows(
        &mut self,
        key: SettingKey,
        entity: Option<Uuid>,
    ) -> impl Future<Output = Result<ScopedRows, KernelError>> + Send;

    /// The planned row `id` of `key`; `None` once it started, was cancelled or never was.
    fn planned(
        &mut self,
        key: SettingKey,
        id: Uuid,
    ) -> impl Future<Output = Result<Option<OverrideRow>, KernelError>> + Send;

    /// Removes planned rows. Refused when one of them has started meanwhile.
    fn cancel(&mut self, ids: &[Uuid]) -> impl Future<Output = Result<(), KernelError>> + Send;

    /// Descendant scopes with an override in force at the proposed effective time.
    fn keeps_own_value(
        &mut self,
        key: SettingKey,
        entity: Option<Uuid>,
        as_of: Timestamp,
    ) -> impl Future<Output = Result<Vec<Uuid>, KernelError>> + Send;

    /// Whom a proposed value reaches at `as_of`.
    fn scope_impact(
        &mut self,
        key: SettingKey,
        entity: Option<Uuid>,
        proposed: SettingValue,
        as_of: Timestamp,
    ) -> impl Future<Output = Result<ScopeImpact, KernelError>> + Send;

    fn insert(
        &mut self,
        row: NewOverride,
    ) -> impl Future<Output = Result<InsertedOverride, ChangeError>> + Send;
}

/// The request to change one setting.
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeSetting {
    /// The wire key, as the caller sent it.
    pub key: String,
    pub scope_entity_id: Option<Uuid>,
    pub value: serde_json::Value,
    /// `None` = as early as the rules allow: now, or after the wait a loosening needs.
    pub effective_from: Option<Timestamp>,
    pub reason_code: String,
    pub reason_note: Option<String>,
    pub expected_version: Option<SettingVersionId>,
    /// The sender confirmed the workers' consent that a change to their disadvantage needs.
    pub worker_consent: bool,
}

/// Who acts, and the request trace for the audit row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actor {
    pub org: OrgId,
    pub user: UserId,
}

/// The facts the authorizer (Cedar `settings_change`) decides on. Loosening
/// requires a fresh step-up; that is Cedar's rule, not this crate's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeFacts {
    pub resource_entities: Vec<Uuid>,
    pub key: SettingKey,
    pub direction: Direction,
    pub step_up: bool,
    pub scope_entity_id: Option<Uuid>,
    pub setup: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SettingChangeView {
    pub id: Uuid,
    pub key: SettingKey,
    pub scope_entity_id: Option<Uuid>,
    pub value: SettingValue,
    #[serde(with = "time::serde::rfc3339")]
    pub effective_from: Timestamp,
    pub direction: Direction,
    pub onboarding_exempt: bool,
}

/// Changes one setting: check, authorize, insert, audit.
///
/// # Errors
/// - `setting_unknown_key` (422) for a key the roster does not have;
/// - a coded [`console_settings_domain::SettingError`] for the first change rule the request breaks;
/// - whatever `authorize` refuses with (fail closed);
/// - store errors as they come.
pub async fn change_setting<S, A>(
    store: &mut S,
    authorize: A,
    actor: Actor,
    cmd: ChangeSetting,
    (trace, request): (TraceContext, AuditRequestContext),
) -> Result<(SettingChangeView, Vec<AuditEvent>), ChangeError>
where
    S: SettingsStore + Send,
    A: FnMut(&ChangeFacts) -> Result<(), KernelError> + Send,
{
    let (plan, row) = plan_setting(store, authorize, actor, cmd, false).await?;
    let step_up_assertion_id = row.step_up_assertion_id;
    let worker_consent = plan.requires.worker_consent;
    let reason_code = row.reason_code.clone();
    let now = row.now;
    let audit = planned::Audit {
        actor,
        now,
        trace,
        request,
    };
    let mut events = Vec::with_capacity(plan.ends.len() + 1);
    if !plan.ends.is_empty() {
        let ended: Vec<Uuid> = plan.ends.iter().map(|row| row.id).collect();
        store.cancel(&ended).await?;
        for row in &plan.ends {
            events.push(audit.cancelled(plan.key, plan.scope_entity_id, row)?);
        }
    }
    let inserted = store.insert(row).await?;
    let view = SettingChangeView {
        id: inserted.id,
        key: plan.key,
        scope_entity_id: plan.scope_entity_id,
        value: plan.value,
        effective_from: plan.effective_from,
        // The trigger compares with one moment only; the plan also with the value in force today.
        direction: plan.direction,
        onboarding_exempt: inserted.onboarding_exempt,
    };
    let mut after =
        serde_json::to_value(&view).map_err(|e| KernelError::internal(e.to_string()))?;
    after["reason_code"] = reason_code.into();
    after["step_up_assertion_id"] = serde_json::json!(step_up_assertion_id);
    if worker_consent {
        after["worker_consent"] = true.into();
    }
    let before = serde_json::json!({ "value": plan.in_force.value });
    events.push(audit.event(
        SETTING_CHANGE_AUDIT_ACTION,
        view.id,
        Some(before),
        Some(after),
    )?);
    Ok((view, events))
}

fn unknown_key(raw: &str) -> KernelError {
    KernelError::validation(format!("unknown setting key: {raw}"))
        .with_code("setting_unknown_key")
        .with_field("key")
}
