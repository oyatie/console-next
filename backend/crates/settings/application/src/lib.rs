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
pub mod reason_codes;
pub use plan::{ChangeError, ScopeImpact, SettingChangePlan, plan_setting};

use console_kernel_core::{
    AuditAction, AuditEvent, AuditRequestContext, KernelError, OrgId, SettingVersionId, Timestamp,
    TraceContext, UserId,
};
use console_settings_domain::code_lists::ValidReason;
use console_settings_domain::{Direction, OverrideRow, ScopeCeiling, SettingKey, SettingValue};
use serde::Serialize;
use std::future::Future;
use uuid::Uuid;

/// The audit action recorded for every accepted change.
pub const SETTING_CHANGE_AUDIT_ACTION: &str = "settings.override_insert";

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

    /// The most specific first chain, and every row of `key` at those scopes or tenant-wide.
    fn rows(
        &mut self,
        key: SettingKey,
        entity: Option<Uuid>,
    ) -> impl Future<Output = Result<(Vec<Uuid>, Vec<OverrideRow>), KernelError>> + Send;

    /// Descendant scopes with an override in force at the proposed effective time.
    fn keeps_own_value(
        &mut self,
        key: SettingKey,
        entity: Option<Uuid>,
        as_of: Timestamp,
    ) -> impl Future<Output = Result<Vec<Uuid>, KernelError>> + Send;

    /// Target scope layer and employee impact counts for a proposed change.
    fn scope_impact(
        &mut self,
        _key: SettingKey,
        entity: Option<Uuid>,
        _proposed: Option<SettingValue>,
        _as_of: Timestamp,
    ) -> impl Future<Output = Result<ScopeImpact, KernelError>> + Send {
        async move {
            Ok(ScopeImpact {
                target_layer: if entity.is_some() {
                    Some(ScopeCeiling::Workplace)
                } else {
                    Some(ScopeCeiling::Tenant)
                },
                affected_people_count: 0,
                out_of_scope_people_count: 0,
                disfavored_people_count: 0,
            })
        }
    }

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
    let reason_code = row.reason_code.clone();
    let now = row.now;
    let inserted = store.insert(row).await?;
    let view = SettingChangeView {
        id: inserted.id,
        key: plan.key,
        scope_entity_id: plan.scope_entity_id,
        value: plan.value,
        effective_from: plan.effective_from,
        direction: inserted.direction,
        onboarding_exempt: inserted.onboarding_exempt,
    };
    // the D0.3 loosening notice (every EXECUTIVE/SUPER_ADMIN and the
    // security contact) is not sent here; `direction` on this audit row is
    // what it keys on. Add with BW-29's security-contact channel.
    let mut after =
        serde_json::to_value(&view).map_err(|e| KernelError::internal(e.to_string()))?;
    after["reason_code"] = reason_code.into();
    after["step_up_assertion_id"] = serde_json::json!(step_up_assertion_id);
    let event = AuditEvent::new(
        Some(actor.user),
        AuditAction::new(SETTING_CHANGE_AUDIT_ACTION)?,
        "tenant_setting_override",
        view.id.to_string(),
        trace,
        now,
    )
    .with_org(actor.org)
    .with_request_context(request)
    .with_snapshots(None, Some(after));
    Ok((view, vec![event]))
}

fn unknown_key(raw: &str) -> KernelError {
    KernelError::validation(format!("unknown setting key: {raw}"))
        .with_code("setting_unknown_key")
        .with_field("key")
}
