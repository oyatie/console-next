// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_settings_domain::approval_policy::{
    ApprovalDelegationInput, ApprovalDocClass, ApprovalDueMode, ApprovalPolicySpec,
    ApprovalPolicyStepSpec, ApprovalResolverKind, ApprovalStepKind, CoHeadRule,
    DEFAULT_DELEGATION_MAX_DAYS, DEFAULT_STEP_BUSINESS_DAYS, compute_step_due_date,
    validate_delegation, validate_policy_spec,
};
use std::collections::HashSet;
use time::macros::date;
use uuid::Uuid;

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
fn due_date_skips_weekends() {
    // 2026-05-01 is Friday; +3 business days -> Mon 5/4, Tue 5/5, Wed 5/6
    let due = compute_step_due_date(
        date!(2026 - 05 - 01),
        3,
        &HashSet::new(),
        None,
        ApprovalDueMode::BusinessDays,
    );
    assert_eq!(due, date!(2026 - 05 - 06));
}

#[test]
fn due_date_skips_korean_public_holidays_and_substitute_holidays() {
    // Children's Day (Tue 2026-05-05) and Buddha's Birthday substitute (Mon 2026-05-25)
    let holidays = HashSet::from([date!(2026 - 05 - 05), date!(2026 - 05 - 25)]);
    // Start Fri 2026-05-01 + 3 business days -> Mon 5/4 (1), skip Tue 5/5, Wed 5/6 (2), Thu 5/7 (3)
    let due = compute_step_due_date(
        date!(2026 - 05 - 01),
        3,
        &holidays,
        None,
        ApprovalDueMode::BusinessDays,
    );
    assert_eq!(due, date!(2026 - 05 - 07));

    // Start Fri 2026-05-22 + 1 business day -> skip Sat 5/23, Sun 5/24, Mon 5/25 -> Tue 5/26
    let after_sub = compute_step_due_date(
        date!(2026 - 05 - 22),
        1,
        &holidays,
        None,
        ApprovalDueMode::BusinessDays,
    );
    assert_eq!(after_sub, date!(2026 - 05 - 26));
}

#[test]
fn due_date_honors_legal_deadline_when_mode_is_legal_deadline() {
    let deadline = date!(2026 - 05 - 14);
    let due = compute_step_due_date(
        date!(2026 - 05 - 01),
        3,
        &HashSet::new(),
        Some(deadline),
        ApprovalDueMode::LegalDeadline,
    );
    assert_eq!(due, deadline);

    // Without a legal_deadline, falls back to advancing business days.
    let fallback = compute_step_due_date(
        date!(2026 - 05 - 01),
        3,
        &HashSet::new(),
        None,
        ApprovalDueMode::LegalDeadline,
    );
    assert_eq!(fallback, date!(2026 - 05 - 06));

    // When due_mode is BusinessDays, legal_deadline is ignored.
    let business = compute_step_due_date(
        date!(2026 - 05 - 01),
        3,
        &HashSet::new(),
        Some(deadline),
        ApprovalDueMode::BusinessDays,
    );
    assert_eq!(business, date!(2026 - 05 - 06));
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
fn policy_validation_enforces_contiguous_steps_and_resolver_targets() {
    let valid = ApprovalPolicySpec {
        doc_class: ApprovalDocClass::OrgStructure,
        due_mode: ApprovalDueMode::BusinessDays,
        default_step_business_days: 3,
        allow_bulk: false,
        allow_return: true,
        allow_delegation: true,
        steps: vec![
            step(1, ApprovalResolverKind::OrgUnitHead, None, None),
            step(2, ApprovalResolverKind::Role, Some("hr_director"), None),
            step(
                3,
                ApprovalResolverKind::NamedUser,
                None,
                Some(Uuid::new_v4()),
            ),
        ],
    };
    assert!(validate_policy_spec(&valid).is_ok());

    // Non-contiguous order refused
    let mut bad_order = valid.clone();
    bad_order.steps[1].step_order = 3;
    let err = validate_policy_spec(&bad_order).unwrap_err();
    assert_eq!(err.code, Some("approval_policy_step_order_invalid"));

    // ROLE missing role_key refused
    let mut missing_role = valid.clone();
    missing_role.steps[1].role_key = Some("   ".into());
    let err = validate_policy_spec(&missing_role).unwrap_err();
    assert_eq!(err.code, Some("approval_policy_role_required"));

    // NAMED_USER missing user_id refused
    let mut missing_user = valid.clone();
    missing_user.steps[2].user_id = None;
    let err = validate_policy_spec(&missing_user).unwrap_err();
    assert_eq!(err.code, Some("approval_policy_user_required"));

    // Out-of-bounds business days refused
    let mut bad_days = valid.clone();
    bad_days.default_step_business_days = 31;
    let err = validate_policy_spec(&bad_days).unwrap_err();
    assert_eq!(err.code, Some("approval_policy_business_days_invalid"));

    // Step override out-of-bounds refused
    let mut bad_override = valid;
    bad_override.steps[0].business_days_override = Some(0);
    let err = validate_policy_spec(&bad_override).unwrap_err();
    assert_eq!(err.code, Some("approval_policy_business_days_invalid"));
}

#[test]
fn delegation_validation_enforces_no_self_valid_range_and_max_days_cap() {
    let alice = Uuid::new_v4();
    let bob = Uuid::new_v4();

    // Exactly 30 inclusive days passes with default cap 30
    let ok_30 = ApprovalDelegationInput {
        delegator_user_id: alice,
        delegate_user_id: bob,
        doc_classes: Some(vec![ApprovalDocClass::Leave, ApprovalDocClass::General]),
        valid_from: date!(2026 - 06 - 01),
        valid_to: date!(2026 - 06 - 30),
        reason: "Annual leave coverage".into(),
    };
    assert!(validate_delegation(&ok_30, DEFAULT_DELEGATION_MAX_DAYS).is_ok());

    // 31 inclusive days fails with cap 30
    let too_long = ApprovalDelegationInput {
        valid_to: date!(2026 - 07 - 01),
        ..ok_30.clone()
    };
    let err = validate_delegation(&too_long, DEFAULT_DELEGATION_MAX_DAYS).unwrap_err();
    assert_eq!(err.code, Some("approval_delegation_max_days_exceeded"));

    // Tenant lowered cap to 7 days -> 10 days fails
    let over_custom_cap = ApprovalDelegationInput {
        valid_to: date!(2026 - 06 - 10),
        ..ok_30.clone()
    };
    let err = validate_delegation(&over_custom_cap, 7).unwrap_err();
    assert_eq!(err.code, Some("approval_delegation_max_days_exceeded"));

    // Self-delegation refused
    let self_del = ApprovalDelegationInput {
        delegate_user_id: alice,
        ..ok_30.clone()
    };
    let err = validate_delegation(&self_del, DEFAULT_DELEGATION_MAX_DAYS).unwrap_err();
    assert_eq!(err.code, Some("approval_delegation_self"));

    // Reversed range refused
    let reversed = ApprovalDelegationInput {
        valid_from: date!(2026 - 06 - 10),
        valid_to: date!(2026 - 06 - 09),
        ..ok_30
    };
    let err = validate_delegation(&reversed, DEFAULT_DELEGATION_MAX_DAYS).unwrap_err();
    assert_eq!(err.code, Some("approval_delegation_range_invalid"));
}
