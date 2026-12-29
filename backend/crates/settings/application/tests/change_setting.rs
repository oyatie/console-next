//! Orchestration branches of `change_setting` over a tiny store fake: the
//! authorizer sees the direction and its refusal writes nothing; a refused
//! rule never reaches the authorizer or the store; a loosening waits out the
//! delay unless the tenant is onboarding. The rules themselves are covered in
//! the domain crate; the trigger in the adapter's DB tests.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_kernel_core::{
    AuditRequestContext, KernelError, OrgId, Timestamp, TraceContext, UserId,
};
use console_settings_application::{
    Actor, ChangeFacts, ChangeSetting, InsertedOverride, NewOverride, ScopeImpact, ScopedRows,
    SettingsStore, StoreFacts, change_setting,
};
use console_settings_domain::{Direction, OverrideRow, ScopeCeiling, SettingKey, SettingValue};
use serde_json::json;
use time::{Duration, macros::datetime};
use uuid::Uuid;

const NOW: Timestamp = datetime!(2026-10-02 09:00 UTC);
const KEY: &str = "approval.delegation.max_days"; // 1..=90, default 30, higher is looser

#[derive(Default)]
struct Fake {
    onboarding: bool,
    inserted: Vec<NewOverride>,
}

impl SettingsStore for Fake {
    async fn facts(&mut self) -> Result<StoreFacts, KernelError> {
        Ok(StoreFacts {
            now: NOW,
            onboarding: self.onboarding,
            setup: false,
        })
    }

    async fn validate_reason(
        &mut self,
        code: &str,
        note: Option<&str>,
    ) -> Result<console_settings_domain::code_lists::ValidReason, KernelError> {
        console_settings_domain::code_lists::validate_reason(
            console_settings_domain::code_lists::ReasonDomain::SettingsChange,
            code,
            note,
            &[],
        )
        .map_err(Into::into)
    }

    async fn record_step_up(
        &mut self,
        _actor: Actor,
        _scope_entity_id: Option<Uuid>,
        _key: SettingKey,
        _value: &SettingValue,
    ) -> Result<Option<Uuid>, KernelError> {
        Ok(None)
    }

    async fn rows(
        &mut self,
        _key: SettingKey,
        _entity: Option<Uuid>,
    ) -> Result<ScopedRows, KernelError> {
        Ok(ScopedRows {
            layer: ScopeCeiling::Tenant,
            chain: _entity.into_iter().collect(),
            rows: Vec::new(),
        })
    }

    async fn planned(
        &mut self,
        _: SettingKey,
        _: Uuid,
    ) -> Result<Option<OverrideRow>, KernelError> {
        Ok(None)
    }

    async fn cancel(&mut self, _: &[Uuid]) -> Result<(), KernelError> {
        panic!("nothing is planned")
    }

    async fn scope_impact(
        &mut self,
        _: SettingKey,
        _: Option<Uuid>,
        _: SettingValue,
        _: Timestamp,
    ) -> Result<ScopeImpact, KernelError> {
        panic!("a write of this setting counts nobody")
    }

    async fn keeps_own_value(
        &mut self,
        _: SettingKey,
        _: Option<Uuid>,
        _: Timestamp,
    ) -> Result<Vec<Uuid>, KernelError> {
        Ok(Vec::new())
    }

    async fn insert(
        &mut self,
        row: NewOverride,
    ) -> Result<InsertedOverride, console_settings_application::ChangeError> {
        self.inserted.push(row);
        Ok(InsertedOverride {
            id: Uuid::nil(),
            direction: Direction::Tighten,
            onboarding_exempt: false,
        })
    }
}

fn cmd(value: serde_json::Value, effective_from: Option<Timestamp>) -> ChangeSetting {
    ChangeSetting {
        key: KEY.to_owned(),
        scope_entity_id: None,
        value,
        effective_from,
        reason_code: "POLICY_REVIEW".to_owned(),
        reason_note: None,
        expected_version: None,
        worker_consent: false,
    }
}

fn actor() -> Actor {
    Actor {
        org: OrgId::one(),
        user: UserId::new(),
    }
}

async fn run(
    store: &mut Fake,
    change: ChangeSetting,
    seen: &mut Option<ChangeFacts>,
    allow: bool,
) -> Result<(), KernelError> {
    change_setting(
        store,
        |facts: &ChangeFacts| {
            *seen = Some(facts.clone());
            if allow {
                Ok(())
            } else {
                Err(KernelError::forbidden("denied"))
            }
        },
        actor(),
        change,
        (TraceContext::generate(), AuditRequestContext::default()),
    )
    .await
    .map_err(|e| match e {
        console_settings_application::ChangeError::Refused(e)
        | console_settings_application::ChangeError::TooSoon { error: e, .. }
        | console_settings_application::ChangeError::Stale { error: e, .. } => e,
    })
    .map(|(view, events)| {
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].target_id, view.id.to_string());
    })
}

#[tokio::test]
async fn a_tightening_is_authorized_with_its_direction_then_inserted_and_audited() {
    let mut store = Fake::default();
    let mut seen = None;
    run(&mut store, cmd(json!(20), None), &mut seen, true)
        .await
        .unwrap();
    assert_eq!(seen.as_ref().unwrap().direction, Direction::Tighten);
    assert_eq!(store.inserted.len(), 1);
    assert_eq!(
        store.inserted[0].effective_from, NOW,
        "omitted = the store's now"
    );
}

#[tokio::test]
async fn an_authorizer_refusal_writes_nothing() {
    let mut store = Fake::default();
    let mut seen = None;
    let err = run(&mut store, cmd(json!(20), None), &mut seen, false)
        .await
        .unwrap_err();
    assert_eq!(err, KernelError::forbidden("denied"));
    assert!(store.inserted.is_empty());
}

#[tokio::test]
async fn a_broken_rule_checks_authority_but_never_reaches_the_store() {
    let mut store = Fake::default();
    let mut seen = None;
    let err = run(&mut store, cmd(json!(91), None), &mut seen, true)
        .await
        .unwrap_err();
    assert_eq!(err.code, Some("setting_out_of_range"));
    assert_eq!(seen.as_ref().unwrap().direction, Direction::Neutral);
    assert!(store.inserted.is_empty());
    seen = None;

    let err = run(
        &mut store,
        ChangeSetting {
            key: "no.such.key".to_owned(),
            ..cmd(json!(1), None)
        },
        &mut seen,
        true,
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, Some("setting_unknown_key"));
    assert_eq!(err.field.as_deref(), Some("key"));
    assert!(seen.is_none());
}

#[tokio::test]
async fn a_loosening_waits_the_delay_unless_the_tenant_is_onboarding() {
    let mut store = Fake::default();
    let mut seen = None;
    let later = NOW + Duration::hours(24);
    let early = later - Duration::seconds(1);
    let err = run(&mut store, cmd(json!(40), Some(early)), &mut seen, true)
        .await
        .unwrap_err();
    assert_eq!(err.code, Some("setting_loosening_too_soon"));

    for date in [Some(later), None] {
        run(&mut store, cmd(json!(40), date), &mut seen, true)
            .await
            .unwrap();
        assert_eq!(seen.as_ref().unwrap().direction, Direction::Loosen);
        let row = store.inserted.last().unwrap();
        assert_eq!(row.effective_from, later, "omitted = the earliest allowed");
    }

    let mut onboarding = Fake {
        onboarding: true,
        ..Fake::default()
    };
    run(&mut onboarding, cmd(json!(40), None), &mut seen, true)
        .await
        .unwrap();
    assert_eq!(onboarding.inserted.len(), 1);
    assert_eq!(onboarding.inserted[0].effective_from, NOW);
}

#[tokio::test]
async fn a_blank_reason_code_is_refused() {
    let mut store = Fake::default();
    let mut seen = None;
    let err = run(
        &mut store,
        ChangeSetting {
            reason_code: "  ".to_owned(),
            ..cmd(json!(20), None)
        },
        &mut seen,
        true,
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, Some("reason_code_invalid"));
}
