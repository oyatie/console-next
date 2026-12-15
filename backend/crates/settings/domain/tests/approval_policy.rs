// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_settings_domain::approval_policy::{
    ApprovalDelegationInput, ApprovalDocClass, ApprovalDueMode, ApprovalPolicySpec,
    ApprovalPolicyStepSpec, ApprovalResolverKind, ApprovalStepKind, CoHeadRule,
    DEFAULT_DELEGATION_MAX_DAYS, DEFAULT_STEP_BUSINESS_DAYS, MAX_POLICY_STEPS,
    compute_step_due_at_kst, compute_step_due_date, validate_delegation, validate_policy_spec,
};
use std::collections::HashSet;
use time::{Date, Month, Time, UtcOffset};
use uuid::Uuid;

fn d(y: i32, m: u8, day: u8) -> Date {
    Date::from_calendar_date(y, Month::try_from(m).unwrap(), day).unwrap()
}

fn step(
    step_order: i32,
    resolver_kind: ApprovalResolverKind,
    role_key: Option<&str>,
    user_id: Option<Uuid>,
) -> ApprovalPolicyStepSpec {
    ApprovalPolicyStepSpec {
        step_order,
        step_kind: ApprovalStepKind::Approve,
        resolver_kind,
        role_key: role_key.map(str::to_owned),
        user_id,
        business_days_override: None,
        allow_acting_head: true,
        co_head_rule: CoHeadRule::Any,
    }
}

#[test]
fn due_date_skips_weekends_and_computes_kst_18_00_deadline() {
    let due = compute_step_due_date(
        d(2026, 5, 1),
        3,
        &HashSet::new(),
        None,
        ApprovalDueMode::BusinessDays,
    );
    assert_eq!(due, d(2026, 5, 6));

    let due_at = compute_step_due_at_kst(
        d(2026, 5, 1),
        3,
        &HashSet::new(),
        None,
        ApprovalDueMode::BusinessDays,
    );
    assert_eq!(due_at.date(), d(2026, 5, 6));
    assert_eq!(due_at.time(), Time::from_hms(18, 0, 0).unwrap());
    assert_eq!(due_at.offset(), UtcOffset::from_hms(9, 0, 0).unwrap());
}

#[test]
fn due_date_skips_korean_public_holidays_and_substitute_holidays() {
    let holidays = HashSet::from([d(2026, 5, 5), d(2026, 5, 25)]);
    let due = compute_step_due_date(
        d(2026, 5, 1),
        3,
        &holidays,
        None,
        ApprovalDueMode::BusinessDays,
    );
    assert_eq!(due, d(2026, 5, 7));

    let after_sub = compute_step_due_date(
        d(2026, 5, 22),
        1,
        &holidays,
        None,
        ApprovalDueMode::BusinessDays,
    );
    assert_eq!(after_sub, d(2026, 5, 26));
}

#[test]
fn due_date_honors_legal_deadline_when_mode_is_legal_deadline() {
    let deadline = d(2026, 5, 14);
    assert_eq!(
        compute_step_due_date(
            d(2026, 5, 1),
            3,
            &HashSet::new(),
            Some(deadline),
            ApprovalDueMode::LegalDeadline,
        ),
        deadline
    );
    assert_eq!(
        compute_step_due_date(
            d(2026, 5, 1),
            3,
            &HashSet::new(),
            None,
            ApprovalDueMode::LegalDeadline,
        ),
        d(2026, 5, 6)
    );
    assert_eq!(
        compute_step_due_date(
            d(2026, 5, 1),
            3,
            &HashSet::new(),
            Some(deadline),
            ApprovalDueMode::BusinessDays,
        ),
        d(2026, 5, 6)
    );
}

#[test]
fn default_policies_use_3_business_days_and_statutory_due_modes() {
    assert_eq!(DEFAULT_STEP_BUSINESS_DAYS, 3);
    assert_eq!(
        ApprovalDocClass::PayrollRun.default_policy().due_mode,
        ApprovalDueMode::LegalDeadline
    );
    assert_eq!(
        ApprovalDocClass::Exit.default_policy().due_mode,
        ApprovalDueMode::LegalDeadline
    );
    assert_eq!(
        ApprovalDocClass::Leave.default_policy().due_mode,
        ApprovalDueMode::BusinessDays
    );
    for doc_class in ApprovalDocClass::ALL {
        let policy = doc_class.default_policy();
        assert_eq!(policy.default_step_business_days, 3);
        assert!(validate_policy_spec(&policy).is_ok());
    }
}

#[test]
fn policy_validation_enforces_grant_holder_and_step_bounds() {
    assert!("ROLE".parse::<ApprovalResolverKind>().is_err());
    assert_eq!(
        "GRANT_HOLDER".parse::<ApprovalResolverKind>().unwrap(),
        ApprovalResolverKind::GrantHolder
    );

    let valid = ApprovalPolicySpec {
        doc_class: ApprovalDocClass::OrgStructure,
        due_mode: ApprovalDueMode::BusinessDays,
        default_step_business_days: 3,
        allow_return: true,
        allow_delegation: true,
        steps: vec![
            step(1, ApprovalResolverKind::OrgUnitHead, None, None),
            step(
                2,
                ApprovalResolverKind::GrantHolder,
                Some("org_change_approve"),
                None,
            ),
            step(
                3,
                ApprovalResolverKind::NamedUser,
                None,
                Some(Uuid::new_v4()),
            ),
        ],
    };
    assert!(validate_policy_spec(&valid).is_ok());

    let mut missing_grant = valid.clone();
    missing_grant.steps[1].role_key = Some("   ".into());
    assert_eq!(
        validate_policy_spec(&missing_grant).unwrap_err().code,
        Some("approval_policy_grant_required")
    );

    let mut too_many = valid;
    too_many.steps = (1..=i32::try_from(MAX_POLICY_STEPS + 1).unwrap())
        .map(|o| step(o, ApprovalResolverKind::OrgUnitHead, None, None))
        .collect();
    assert_eq!(
        validate_policy_spec(&too_many).unwrap_err().code,
        Some("approval_policy_steps_invalid")
    );
}

#[test]
fn a_policy_whose_steps_decide_nothing_is_refused() {
    let mut reference_only = ApprovalPolicySpec {
        doc_class: ApprovalDocClass::OrgStructure,
        due_mode: ApprovalDueMode::BusinessDays,
        default_step_business_days: 3,
        allow_return: true,
        allow_delegation: true,
        steps: vec![step(1, ApprovalResolverKind::OrgUnitHead, None, None)],
    };
    reference_only.steps[0].step_kind = ApprovalStepKind::Reference;
    assert_eq!(
        validate_policy_spec(&reference_only).unwrap_err().code,
        Some("approval_policy_no_decision_step")
    );
    // No steps at all keeps the built-in route.
    reference_only.steps.clear();
    assert!(validate_policy_spec(&reference_only).is_ok());
}

#[test]
fn an_org_change_policy_names_no_reader_it_would_never_tell() {
    let mut mixed = ApprovalPolicySpec {
        doc_class: ApprovalDocClass::OrgStructure,
        due_mode: ApprovalDueMode::BusinessDays,
        default_step_business_days: 3,
        allow_return: true,
        allow_delegation: true,
        steps: vec![
            step(1, ApprovalResolverKind::OrgUnitHead, None, None),
            step(2, ApprovalResolverKind::OrgUnitHead, None, None),
        ],
    };
    mixed.steps[1].step_kind = ApprovalStepKind::Reference;
    let refused = validate_policy_spec(&mixed).unwrap_err();
    assert_eq!(refused.code, Some("approval_policy_step_kind_invalid"));
    assert_eq!(refused.field.as_deref(), Some("steps"));
}

#[test]
fn delegation_validation_enforces_actor_safety_backdate_and_max_days() {
    let today = d(2026, 12, 10);
    let delegator = Uuid::new_v4();
    let delegate = Uuid::new_v4();
    let admin = Uuid::new_v4();

    let base = ApprovalDelegationInput {
        delegator_user_id: delegator,
        delegate_user_id: delegate,
        doc_classes: Some(vec![ApprovalDocClass::OrgStructure]),
        valid_from: today,
        valid_to: d(2026, 12, 20),
        reason: "Leave cover".into(),
    };
    assert!(validate_delegation(&base, delegator, today, DEFAULT_DELEGATION_MAX_DAYS).is_ok());

    // Only the delegator hands over their authority: an administrator acting on their
    // behalf, or the delegate appointing themselves, is refused.
    for actor in [admin, delegate] {
        let refused =
            validate_delegation(&base, actor, today, DEFAULT_DELEGATION_MAX_DAYS).unwrap_err();
        assert_eq!(refused.code, Some("approval_delegation_not_delegator"));
        assert_eq!(refused.kind, console_kernel_core::ErrorKind::Forbidden);
    }

    // Backdated valid_from is refused.
    let mut backdated = base.clone();
    backdated.valid_from = d(2026, 12, 9);
    let err =
        validate_delegation(&backdated, delegator, today, DEFAULT_DELEGATION_MAX_DAYS).unwrap_err();
    assert_eq!(err.code, Some("approval_delegation_backdated"));

    // Self-delegation is refused.
    let mut self_del = base.clone();
    self_del.delegate_user_id = delegator;
    assert_eq!(
        validate_delegation(&self_del, delegator, today, DEFAULT_DELEGATION_MAX_DAYS)
            .unwrap_err()
            .code,
        Some("approval_delegation_self")
    );

    // Exceeding max days is refused.
    let mut long = base;
    long.valid_to = d(2027, 2, 1);
    assert_eq!(
        validate_delegation(&long, delegator, today, DEFAULT_DELEGATION_MAX_DAYS)
            .unwrap_err()
            .code,
        Some("approval_delegation_max_days_exceeded")
    );
}
