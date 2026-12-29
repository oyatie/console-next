//! Settings registry (BW-00) on Postgres: the append-only, effective-dated
//! `tenant_setting_overrides` table, the in-transaction read path other
//! contexts resolve values with, and the facade the REST crate calls.
//!
//! Every query runs on an armed transaction (`with_org_conn` /
//! `with_audits`), so RLS scopes it to the caller's tenant.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod approval_delegation;
mod approval_delegation_helpers;
pub mod approval_due;
pub mod approval_policy;
mod approval_route;
pub mod attestations;
mod impact;
mod planned;
mod read;
mod reason_codes;
mod reason_stats;
mod reason_tx;
mod tx;

pub use approval_delegation::{
    APPROVAL_DELEGATION_CREATE_AUDIT_ACTION, APPROVAL_DELEGATION_REVOKE_AUDIT_ACTION,
    ApprovalDelegationView, ApprovalDelegationsList, create_delegation, list_delegations,
    revoke_delegation,
};
pub use approval_policy::{
    APPROVAL_POLICY_SAVE_AUDIT_ACTION, ApprovalPolicyStepView, ApprovalPolicyView,
    compute_due_at_in_tx, list_active_policies, save_policy_version,
};
pub use approval_route::{
    ApprovalRoute, approval_route_configured_in_tx, approval_routes_for_read_in_tx,
    approval_routes_in_tx,
};
pub use attestations::{
    NewOvertimeAttestation, OvertimeRuleAttestation, list_attestations, record_attestation,
    resolve_overtime_recognition_on_date_in_tx,
};
pub use planned::{PlannedLoosening, planned_loosenings_in_tx};
pub use read::{
    EffectiveSetting, EffectiveSettings, LegalBasis, OverrideRecord, ResolvedSettings,
    ScheduledValue, SettingHistory, deadline_due_soon_days_in_tx, load_rows_in_tx, resolve_in_tx,
};
pub use reason_codes::{CatalogEntry, validate_reason_in_tx};
pub use reason_stats::{CodeCount, SourceStats};
pub use tx::{STEP_UP_FAILED, StepUp, settings_change_binding};

use console_kernel_core::{
    AuditRequestContext, KernelError, OrgId, SettingVersionId, Timestamp, TraceContext,
};
use console_platform_db::{DbError, with_audits, with_org_conn};
use console_settings_application::{
    Actor, ChangeError, ChangeFacts, ChangeSetting, SettingChangePlan, SettingChangeView,
    change_setting, plan_setting,
};
use console_settings_domain::SettingKey;
use sqlx::PgPool;
use uuid::Uuid;

/// A refusal or failure from the facade: a coded domain/rule error, or a
/// transaction-level database failure.
#[derive(Debug)]
pub enum PgSettingsError {
    Domain(KernelError),
    TooSoon {
        error: KernelError,
        earliest: Timestamp,
    },
    Stale {
        error: KernelError,
        current_version: Option<SettingVersionId>,
    },
    Db(DbError),
}

impl From<ChangeError> for PgSettingsError {
    fn from(error: ChangeError) -> Self {
        match error {
            ChangeError::Refused(e) => Self::Domain(e),
            ChangeError::TooSoon { error, earliest } => Self::TooSoon { error, earliest },
            ChangeError::Stale {
                error,
                current_version,
            } => Self::Stale {
                error,
                current_version,
            },
        }
    }
}

impl From<KernelError> for PgSettingsError {
    fn from(error: KernelError) -> Self {
        Self::Domain(error)
    }
}

impl From<DbError> for PgSettingsError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

#[derive(Clone)]
pub struct PgSettingsStore {
    pool: PgPool,
}

impl PgSettingsStore {
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    #[must_use]
    pub const fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Changes one setting in one audited transaction. `authorize` decides
    /// who may (Cedar `settings_change`) from the change's facts. `step_up` is checked and
    /// recorded in the same transaction, so a refused change leaves no trace of it.
    ///
    /// # Errors
    /// See [`change_setting`]; database failures as [`PgSettingsError::Db`].
    pub async fn change_setting<A>(
        &self,
        actor: Actor,
        cmd: ChangeSetting,
        step_up: Option<StepUp>,
        audit: (TraceContext, AuditRequestContext),
        authorize: A,
    ) -> Result<SettingChangeView, PgSettingsError>
    where
        A: FnMut(&ChangeFacts) -> Result<(), KernelError> + Send + 'static,
    {
        with_audits(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                lock_key(tx.as_mut(), actor.org, &cmd.key).await?;
                let mut port = tx::PgSettingsTx {
                    tx,
                    org: actor.org,
                    write: true,
                    step_up,
                };
                change_setting(&mut port, authorize, actor, cmd, audit)
                    .await
                    .map_err(PgSettingsError::from)
            })
        })
        .await
    }

    pub async fn plan_setting<A>(
        &self,
        actor: Actor,
        cmd: ChangeSetting,
        authorize: A,
    ) -> Result<SettingChangePlan, PgSettingsError>
    where
        A: FnMut(&ChangeFacts) -> Result<(), KernelError> + Send + 'static,
    {
        with_org_conn(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                let mut port = tx::PgSettingsTx {
                    tx,
                    org: actor.org,
                    write: false,
                    step_up: None,
                };
                plan_setting(&mut port, authorize, actor, cmd, true)
                    .await
                    .map(|(plan, _)| plan)
                    .map_err(PgSettingsError::from)
            })
        })
        .await
    }

    /// Every key, resolved now for `entity` (or tenant-wide), with the rows
    /// scheduled to take effect later. Historical document retention also resolves closed scopes.
    ///
    /// # Errors
    /// Internal on a query failure or a stored value that no longer parses.
    pub async fn list_effective(
        &self,
        org: OrgId,
        entity: Option<Uuid>,
    ) -> Result<EffectiveSettings, PgSettingsError> {
        self.list_effective_inner(org, entity, false).await
    }

    /// Resolve the live settings registry; inactive target scopes are refused.
    pub async fn list_live_effective(
        &self,
        org: OrgId,
        entity: Option<Uuid>,
    ) -> Result<EffectiveSettings, PgSettingsError> {
        self.list_effective_inner(org, entity, true).await
    }

    async fn list_effective_inner(
        &self,
        org: OrgId,
        entity: Option<Uuid>,
        live_scope: bool,
    ) -> Result<EffectiveSettings, PgSettingsError> {
        with_org_conn(&self.pool, org, move |tx| {
            Box::pin(async move {
                let now: Timestamp = sqlx::query_scalar("SELECT now()")
                    .fetch_one(tx.as_mut())
                    .await
                    .map_err(DbError::Sqlx)?;
                if live_scope {
                    tx::require_live_scope(tx.as_mut(), org, entity).await?;
                }
                let (chain, rows) = console_platform_db::settings_read::load_scoped_rows_in_tx(
                    tx.as_mut(),
                    org,
                    SettingKey::ALL,
                    entity,
                    !live_scope,
                )
                .await?;
                let mut items = read::effective_settings(&rows, &chain, now);
                if live_scope {
                    planned::name_planners(tx.as_mut(), org, &mut items).await?;
                    attestations::say_unconfirmed(tx.as_mut(), org, entity, now, &mut items)
                        .await?;
                }
                Ok(EffectiveSettings {
                    items,
                    resource_entities: chain.iter().map(|scope| scope.id).collect(),
                })
            })
        })
        .await
    }

    /// What was stored for one key at `entity`, the scopes above it and the tenant, newest first.
    ///
    /// # Errors
    /// `setting_scope_unknown` for a scope that is not live; internal on a query failure.
    pub async fn history(
        &self,
        org: OrgId,
        key: SettingKey,
        entity: Option<Uuid>,
    ) -> Result<SettingHistory, PgSettingsError> {
        with_org_conn(&self.pool, org, move |tx| {
            Box::pin(async move {
                tx::require_live_scope(tx.as_mut(), org, entity).await?;
                let (chain, _) = load_rows_in_tx(tx.as_mut(), org, &[key], entity).await?;
                let resource_entities: Vec<Uuid> = chain.iter().map(|scope| scope.id).collect();
                Ok(SettingHistory {
                    items: read::history_in_tx(tx.as_mut(), org, key, &resource_entities).await?,
                    resource_entities,
                })
            })
        })
        .await
    }
}

/// Serializes every scope of a key: an inherited tenant value can also become stale.
pub(crate) async fn lock_key(
    conn: &mut sqlx::PgConnection,
    org: OrgId,
    key: &str,
) -> Result<(), PgSettingsError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("console.settings|{org}|{key}"))
        .execute(conn)
        .await
        .map_err(DbError::Sqlx)?;
    Ok(())
}
