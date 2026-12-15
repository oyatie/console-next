// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use console_kernel_core::{
    AuditRequestContext, KernelError, OrgId, Timestamp, TraceContext, UserId,
};
use console_settings_application::{
    Actor, ChangeError, ChangeSetting, InsertedOverride, NewOverride, SettingsStore, StoreFacts,
    change_setting, plan_setting,
};
use console_settings_domain::code_lists::{ReasonDomain, ValidReason, validate_reason};
use console_settings_domain::{Direction, LOOSENING_DELAY, OverrideRow, SettingKey, SettingValue};
use serde_json::{Value, json};
use time::{Duration, macros::datetime};
use uuid::Uuid;

const NOW: Timestamp = datetime!(2026-10-27 09:00 UTC);
#[derive(Default)]
struct Fake {
    rows: Vec<OverrideRow>,
    inserted: usize,
    step_up_reads: usize,
    onboarding: bool,
    setup: bool,
    verified: bool,
}
impl SettingsStore for Fake {
    async fn facts(&mut self) -> Result<StoreFacts, KernelError> {
        Ok(StoreFacts {
            now: NOW,
            onboarding: self.onboarding,
            setup: self.setup,
        })
    }
    async fn validate_reason(
        &mut self,
        code: &str,
        note: Option<&str>,
    ) -> Result<ValidReason, KernelError> {
        validate_reason(ReasonDomain::SettingsChange, code, note, &[]).map_err(Into::into)
    }
    async fn resolve_step_up(
        &mut self,
        _: Actor,
        _: Option<Uuid>,
        _: Option<Uuid>,
        _: SettingKey,
        _: &SettingValue,
    ) -> Result<bool, KernelError> {
        self.step_up_reads += 1;
        Ok(self.verified)
    }
    async fn rows(
        &mut self,
        _: SettingKey,
        _: Option<Uuid>,
    ) -> Result<(Vec<Uuid>, Vec<OverrideRow>), KernelError> {
        Ok((Vec::new(), self.rows.clone()))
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
        _: NewOverride,
    ) -> Result<InsertedOverride, console_settings_application::ChangeError> {
        self.inserted += 1;
        Ok(InsertedOverride {
            id: Uuid::new_v4(),
            direction: Direction::Tighten,
            onboarding_exempt: false,
        })
    }
}
fn actor() -> Actor {
    Actor {
        org: OrgId::one(),
        user: UserId::new(),
    }
}
fn cmd(value: Value) -> ChangeSetting {
    ChangeSetting {
        key: "approval.delegation.max_days".into(),
        scope_entity_id: None,
        value,
        effective_from: None,
        reason_code: "POLICY_REVIEW".into(),
        reason_note: None,
        step_up_assertion_id: None,
        expected_version: None,
    }
}
fn refused(error: ChangeError) -> KernelError {
    match error {
        ChangeError::Refused(e)
        | ChangeError::TooSoon { error: e, .. }
        | ChangeError::Stale { error: e, .. } => e,
    }
}

#[tokio::test]
async fn dry_run_inserts_nothing_and_audits_nothing() {
    let mut store = Fake::default();
    let (plan, _) = plan_setting(&mut store, |_| Ok(()), actor(), cmd(json!(20)), true)
        .await
        .unwrap();
    assert_eq!(plan.path, "direct");
    assert_eq!(store.inserted, 0);
    assert_eq!(store.step_up_reads, 0);
}

#[tokio::test]
async fn dry_run_refusal_equals_write_refusal() {
    let mut backdated = cmd(json!(20));
    backdated.effective_from = Some(NOW - Duration::seconds(1));
    let mut unknown = cmd(json!(20));
    unknown.key = "no.such.key".into();
    for (change, code) in [
        (cmd(json!(91)), "setting_out_of_range"),
        (backdated, "setting_backdated"),
        (cmd(json!(40)), "setting_loosening_too_soon"),
        (cmd(json!("bad")), "setting_value_invalid"),
        (unknown, "setting_unknown_key"),
    ] {
        let mut store = Fake::default();
        let preview = refused(
            plan_setting(&mut store, |_| Ok(()), actor(), change.clone(), true)
                .await
                .unwrap_err(),
        );
        let write = refused(
            change_setting(
                &mut store,
                |_| Ok(()),
                actor(),
                change,
                (TraceContext::generate(), AuditRequestContext::default()),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(preview.code, Some(code));
        assert_eq!(preview, write);
        assert_eq!(store.inserted, 0);
    }
    for code in ["out_of_scope", "scope_tenant_wide_only", "forbidden"] {
        let mut store = Fake::default();
        let deny = |_: &_| Err(KernelError::forbidden("denied").with_code(code));
        let preview = refused(
            plan_setting(&mut store, deny, actor(), cmd(json!(20)), true)
                .await
                .unwrap_err(),
        );
        let write = refused(
            change_setting(
                &mut store,
                deny,
                actor(),
                cmd(json!(20)),
                (TraceContext::generate(), AuditRequestContext::default()),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(preview.code, Some(code));
        assert_eq!(preview, write);
    }
}

#[tokio::test]
async fn loosen_reports_step_up_delayed_with_earliest() {
    let mut change = cmd(json!(40));
    change.effective_from = Some(NOW + LOOSENING_DELAY);
    let (plan, _) = plan_setting(
        &mut Fake::default(),
        |facts| {
            assert!(facts.step_up);
            Ok(())
        },
        actor(),
        change.clone(),
        true,
    )
    .await
    .unwrap();
    assert_eq!(plan.path, "step_up_delayed");
    assert_eq!(plan.earliest_effective_from, NOW + LOOSENING_DELAY);
    assert!(plan.requires.reason && plan.requires.step_up && !plan.requires.second_person);
    let error = change_setting(
        &mut Fake::default(),
        |facts| {
            if facts.direction == Direction::Neutral {
                return Ok(());
            }
            assert!(!facts.step_up);
            Err(KernelError::forbidden("step-up").with_code("step_up_required"))
        },
        actor(),
        change,
        (TraceContext::generate(), AuditRequestContext::default()),
    )
    .await
    .unwrap_err();
    assert_eq!(refused(error).code, Some("step_up_required"));
}

#[tokio::test]
async fn in_setup_a_loosening_applies_at_once_with_no_step_up() {
    let store = || Fake {
        onboarding: true,
        setup: true,
        ..Fake::default()
    };
    let (plan, _) = plan_setting(&mut store(), |_| Ok(()), actor(), cmd(json!(40)), true)
        .await
        .unwrap();
    assert_eq!(plan.path, "direct");
    assert!(!plan.requires.step_up);
    assert_eq!(plan.earliest_effective_from, NOW);
    change_setting(
        &mut store(),
        |facts| {
            assert!(facts.setup && !facts.step_up);
            Ok(())
        },
        actor(),
        cmd(json!(40)),
        (TraceContext::generate(), AuditRequestContext::default()),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn onboarding_and_neutral_report_only_current_enforcement() {
    for (onboarding, value, path, step_up) in
        [(true, 40, "step_up", true), (false, 30, "direct", false)]
    {
        let (plan, _) = plan_setting(
            &mut Fake {
                onboarding,
                ..Fake::default()
            },
            |_| Ok(()),
            actor(),
            cmd(json!(value)),
            true,
        )
        .await
        .unwrap();
        assert_eq!(plan.path, path);
        assert_eq!(plan.requires.step_up, step_up);
        assert_eq!(plan.earliest_effective_from, NOW);
    }
}

#[tokio::test]
async fn a_write_stores_only_a_verified_step_up_id_and_a_preview_stores_none() {
    for (dry_run, verified) in [(false, false), (false, true), (true, true)] {
        let mut store = Fake {
            verified,
            ..Fake::default()
        };
        let mut change = cmd(json!(20));
        let ceremony = Uuid::new_v4();
        change.step_up_assertion_id = Some(ceremony);
        let (_, row) = plan_setting(
            &mut store,
            |facts| {
                if facts.direction != Direction::Neutral {
                    assert_eq!(facts.step_up, dry_run || verified);
                }
                Ok(())
            },
            actor(),
            change,
            dry_run,
        )
        .await
        .unwrap();
        assert_eq!(
            row.step_up_assertion_id,
            if !dry_run && verified {
                Some(ceremony)
            } else {
                None
            }
        );
        assert_eq!(store.step_up_reads, usize::from(!dry_run));
    }
}

#[tokio::test]
async fn undeclared_facts_report_null_and_refuse_an_expected_default_version() {
    let mut change = cmd(json!(true));
    change.key = "corporate.small_company_383_proviso".into();
    change.effective_from = Some(NOW + LOOSENING_DELAY);
    let (plan, _) = plan_setting(
        &mut Fake::default(),
        |_| Ok(()),
        actor(),
        change.clone(),
        true,
    )
    .await
    .unwrap();
    assert_eq!(
        serde_json::to_value(plan).unwrap()["in_force"],
        json!({"value": null, "version": null, "scope_entity_id": null})
    );
    change.expected_version = Some(console_kernel_core::SettingVersionId::CodeDefault);
    let error = plan_setting(&mut Fake::default(), |_| Ok(()), actor(), change, true)
        .await
        .unwrap_err();
    assert!(
        matches!(error, ChangeError::Stale { current_version: None, error } if error.code == Some("setting_version_stale"))
    );
}

#[path = "dry_run/authorization.rs"]
mod authorization;
