//! The [`SettingsStore`] port on one armed transaction. The `BEFORE INSERT`
//! trigger is the authority on the change rules; a refusal it raises (a race
//! with a concurrent change, or onboarding ending) maps back to the same coded
//! [`SettingError`] the domain check returns.

use crate::impact::{compute_scope_impact, descendant_overrides};
use crate::planned;
use crate::read::{db_error, load_rows_in_tx, parse_direction};
use crate::reason_codes::validate_reason_in_tx;
use console_kernel_core::{KernelError, OrgId, Timestamp};
use console_platform_auth::{
    AuthError, MobilePasskeyStepUpBinding, MobilePasskeyStepUpEnvelope,
    MobilePasskeyStepUpVerificationError, MobileStepUpActionKind, PasskeyService,
};
use console_platform_db::settings_read::SettingLayerKind;
use console_settings_application::{
    Actor, ChangeError, InsertedOverride, NewOverride, ScopeImpact, ScopedRows, SettingsStore,
    StoreFacts,
};
use console_settings_domain::code_lists::{ReasonDomain, ValidReason};
use console_settings_domain::{
    LOOSENING_DELAY, OverrideRow, ScopeCeiling, SettingError, SettingKey, SettingValue,
};
use sha2::Digest;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

/// The passkey signature sent with a change, and the service that checks it.
pub struct StepUp {
    pub passkeys: PasskeyService,
    pub envelope: MobilePasskeyStepUpEnvelope,
}

pub(crate) struct PgSettingsTx<'a, 'c> {
    pub(crate) tx: &'a mut Transaction<'c, Postgres>,
    pub(crate) org: OrgId,
    /// A write holds the setup phase it reads; a preview reads it without a lock, so it never
    /// takes a transaction id.
    pub(crate) write: bool,
    pub(crate) step_up: Option<StepUp>,
}

/// What a settings change is signed for: this key, this value, this scope (nil is the whole company).
#[must_use]
pub fn settings_change_binding(
    scope_entity_id: Option<Uuid>,
    key: SettingKey,
    value: &SettingValue,
) -> MobilePasskeyStepUpBinding {
    let payload = serde_json::json!({"key": key.as_str(), "value": value}).to_string();
    MobilePasskeyStepUpBinding::bound(
        MobileStepUpActionKind::SettingsChange,
        scope_entity_id.unwrap_or(Uuid::nil()),
        hex::encode(sha2::Sha256::digest(payload.as_bytes())),
    )
}

pub(crate) async fn require_live_scope(
    conn: &mut sqlx::PgConnection,
    org: OrgId,
    entity: Option<Uuid>,
) -> Result<(), KernelError> {
    if let Some(entity) = entity {
        // The unit that stands for a workplace has the workplace's chain and is not in it: nothing reads what is set there.
        let live: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM setting_scope_chain($1, $2) WHERE scope_id = $2)",
        )
        .bind(org.as_uuid())
        .bind(entity)
        .fetch_one(conn)
        .await
        .map_err(db_error)?;
        if !live {
            tracing::warn!(code = "setting_scope_unknown", "settings scope refused");
            return Err(KernelError::validation("unknown or inactive setting scope")
                .with_code("setting_scope_unknown")
                .with_field("scope_entity_id"));
        }
    }
    Ok(())
}

/// The code of a signature that does not verify. The kernel has no kind for it: the REST face answers 401.
pub const STEP_UP_FAILED: &str = "passkey_step_up_failed";

/// The reason recorded for a setting changed during SETUP without one.
const SETUP_REASON: &str = "SETUP_ENTRY";

impl SettingsStore for PgSettingsTx<'_, '_> {
    async fn facts(&mut self) -> Result<StoreFacts, KernelError> {
        // A write reads the phase under a share lock: a go-live racing it waits for it to commit,
        // so a loosening never takes the setup path once the tenant is live.
        let phase: Option<String> = sqlx::query_scalar(if self.write {
            "SELECT phase FROM tenant_phase WHERE org_id = $1 FOR SHARE"
        } else {
            "SELECT phase FROM tenant_phase WHERE org_id = $1"
        })
        .bind(self.org.as_uuid())
        .fetch_optional(self.tx.as_mut())
        .await
        .map_err(db_error)?;
        let row = sqlx::query(
            "SELECT clock_timestamp() AS now, tenant_setting_onboarding($1) AS onboarding",
        )
        .bind(self.org.as_uuid())
        .fetch_one(self.tx.as_mut())
        .await
        .map_err(db_error)?;
        Ok(StoreFacts {
            now: row.try_get("now").map_err(db_error)?,
            onboarding: row.try_get("onboarding").map_err(db_error)?,
            setup: phase.as_deref() == Some("SETUP"),
        })
    }

    async fn validate_reason(
        &mut self,
        code: &str,
        note: Option<&str>,
    ) -> Result<ValidReason, KernelError> {
        // Setup asks no reason (owner): a blank one records SETUP_ENTRY. A write reads the phase
        // FOR SHARE so go-live waits; a preview reads it without a lock, as in facts().
        if code.trim().is_empty() {
            let setup: Option<bool> = sqlx::query_scalar(if self.write {
                "SELECT phase = 'SETUP' FROM tenant_phase WHERE org_id = $1 FOR SHARE"
            } else {
                "SELECT phase = 'SETUP' FROM tenant_phase WHERE org_id = $1"
            })
            .bind(self.org.as_uuid())
            .fetch_optional(self.tx.as_mut())
            .await
            .map_err(db_error)?;
            if setup == Some(true) {
                return Ok(ValidReason {
                    domain: ReasonDomain::SettingsChange,
                    code: SETUP_REASON.to_owned(),
                    note: None,
                    involuntary: false,
                    notice_required: false,
                });
            }
        }
        validate_reason_in_tx(
            self.tx.as_mut(),
            self.org,
            ReasonDomain::SettingsChange,
            code,
            note,
        )
        .await
    }

    async fn record_step_up(
        &mut self,
        actor: Actor,
        scope_entity_id: Option<Uuid>,
        key: SettingKey,
        value: &SettingValue,
    ) -> Result<Option<Uuid>, KernelError> {
        let Some(StepUp { passkeys, envelope }) = self.step_up.take() else {
            return Ok(None);
        };
        let expected = settings_change_binding(scope_entity_id, key, value);
        passkeys
            .verify_and_record_step_up_in_tx(self.tx, envelope, *actor.user.as_uuid(), &expected)
            .await
            .map(Some)
            .map_err(|error| match error {
                MobilePasskeyStepUpVerificationError::Auth(
                    error @ (AuthError::Sqlx(_) | AuthError::Db(_)),
                ) => KernelError::internal(error.to_string()),
                _ => KernelError::forbidden("the passkey signature does not fit this change")
                    .with_code(STEP_UP_FAILED),
            })
    }

    async fn rows(
        &mut self,
        key: SettingKey,
        entity: Option<Uuid>,
    ) -> Result<ScopedRows, KernelError> {
        require_live_scope(self.tx.as_mut(), self.org, entity).await?;
        let (chain, mut rows) = load_rows_in_tx(self.tx.as_mut(), self.org, &[key], entity).await?;
        Ok(ScopedRows {
            layer: match chain.first().map(|scope| scope.layer) {
                None => ScopeCeiling::Tenant,
                Some(SettingLayerKind::LegalEntity) => ScopeCeiling::LegalEntity,
                Some(SettingLayerKind::Department) => ScopeCeiling::Department,
                Some(SettingLayerKind::Person) => ScopeCeiling::Person,
                Some(_) => ScopeCeiling::Workplace,
            },
            chain: chain.into_iter().map(|scope| scope.id).collect(),
            rows: rows.remove(&key).unwrap_or_default(),
        })
    }

    async fn planned(
        &mut self,
        key: SettingKey,
        id: Uuid,
    ) -> Result<Option<OverrideRow>, KernelError> {
        planned::planned_in_tx(self.tx.as_mut(), self.org, key, id).await
    }

    async fn cancel(&mut self, ids: &[Uuid]) -> Result<(), KernelError> {
        planned::cancel_in_tx(self.tx.as_mut(), self.org, ids).await
    }

    async fn insert(&mut self, row: NewOverride) -> Result<InsertedOverride, ChangeError> {
        let value =
            serde_json::to_value(row.value).map_err(|e| KernelError::internal(e.to_string()))?;
        let inserted = sqlx::query(
            "INSERT INTO tenant_setting_overrides
                 (org_id, scope_entity_id, key, value, effective_from, set_by,
                  reason_code, reason_note, step_up_assertion_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             RETURNING id, direction, onboarding_exempt",
        )
        .bind(self.org.as_uuid())
        .bind(row.scope_entity_id)
        .bind(row.key.as_str())
        .bind(value)
        .bind(row.effective_from)
        .bind(row.set_by.as_uuid())
        .bind(&row.reason_code)
        .bind(&row.reason_note)
        .bind(row.step_up_assertion_id)
        .fetch_one(self.tx.as_mut())
        .await
        .map_err(|e| insert_error(&row, e))?;
        let direction: String = inserted.try_get("direction").map_err(db_error)?;
        Ok(InsertedOverride {
            id: inserted.try_get("id").map_err(db_error)?,
            direction: parse_direction(&direction),
            onboarding_exempt: inserted.try_get("onboarding_exempt").map_err(db_error)?,
        })
    }

    async fn keeps_own_value(
        &mut self,
        key: SettingKey,
        entity: Option<Uuid>,
        as_of: Timestamp,
    ) -> Result<Vec<Uuid>, KernelError> {
        descendant_overrides(self.tx.as_mut(), self.org, key, entity, as_of).await
    }

    async fn scope_impact(
        &mut self,
        key: SettingKey,
        entity: Option<Uuid>,
        proposed: SettingValue,
        as_of: Timestamp,
    ) -> Result<ScopeImpact, KernelError> {
        compute_scope_impact(self.tx.as_mut(), self.org, key, entity, proposed, as_of).await
    }
}

fn insert_error(row: &NewOverride, error: sqlx::Error) -> ChangeError {
    let key = row.key;
    if matches!(&error, sqlx::Error::Database(db) if db.message() == "setting_scope_unknown") {
        return KernelError::validation("unknown or inactive setting scope")
            .with_code("setting_scope_unknown")
            .with_field("scope_entity_id")
            .into();
    }
    if let sqlx::Error::Database(db) = &error {
        match db.code().as_deref() {
            Some("23514") => {
                let refusal = match db.message() {
                    "setting_not_editable" => Some(SettingError::NotEditable(key)),
                    "setting_scope_not_allowed" => Some(SettingError::ScopeNotAllowed(key)),
                    "setting_tenant_root_disallowed" => {
                        Some(SettingError::TenantRootDisallowed(key))
                    }
                    "setting_person_disfavorable" => {
                        Some(SettingError::PersonOverrideDisfavorable(key))
                    }
                    "setting_unknown_key" | "setting_value_invalid" => {
                        Some(SettingError::InvalidValue(key))
                    }
                    "setting_out_of_range" => Some(SettingError::OutOfRange(key)),
                    "setting_backdated" => Some(SettingError::Backdated(key)),
                    "setting_loosening_delay" => Some(SettingError::LooseningTooSoon {
                        key,
                        earliest: row.now + LOOSENING_DELAY,
                    }),
                    _ => None,
                };
                if let Some(refusal) = refusal {
                    return refusal.into();
                }
            }
            Some("23505") => {
                return KernelError::conflict(
                    "a value for this setting already takes effect at that time",
                )
                .with_code("setting_effective_from_taken")
                .with_field("effective_from")
                .into();
            }
            _ => {}
        }
    }
    db_error(error).into()
}

#[cfg(test)]
#[path = "tx_phase_tests.rs"]
mod phase_tests;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    #[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
    async fn insert_maps_scope_closed_after_planning_to_validation(pool: sqlx::PgPool) {
        let org = OrgId::new();
        let user = console_platform_test_support::seed_org_and_super_admin(
            &pool,
            *org.as_uuid(),
            "insert",
        )
        .await;
        let entity = Uuid::new_v4();
        sqlx::query("INSERT INTO legal_entities(org_id,id,biz_kind,created_change_mode,created_by,closed_on,close_reason_code) VALUES($1,$2,'INDIVIDUAL','SETUP',$3,CURRENT_DATE,'BUSINESS_CLOSED')")
            .bind(org.as_uuid()).bind(entity).bind(user.as_uuid()).execute(&pool).await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        let now = sqlx::query_scalar("SELECT clock_timestamp()")
            .fetch_one(tx.as_mut())
            .await
            .unwrap();
        let error = PgSettingsTx {
            tx: &mut tx,
            org,
            write: true,
            step_up: None,
        }
        .insert(NewOverride {
            key: "approval.delegation.max_days".parse().unwrap(),
            scope_entity_id: Some(entity),
            value: SettingValue::Int(10),
            effective_from: now,
            set_by: user,
            reason_code: "POLICY_REVIEW".into(),
            reason_note: None,
            step_up_assertion_id: None,
            now,
        })
        .await
        .unwrap_err();
        let ChangeError::Refused(error) = error else {
            panic!("{error:?}")
        };
        assert_eq!(error.kind, console_kernel_core::ErrorKind::Validation);
        assert_eq!(error.code, Some("setting_scope_unknown"));
    }
}
