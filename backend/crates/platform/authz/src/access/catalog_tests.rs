//! AX-2 catalog: tags, offered levels, normalization.

use super::super::catalog::*;
use super::*;

#[test]
fn every_tag_lands_on_an_offered_level_of_a_grantable_domain() {
    for (feature, domain, level) in tagged() {
        assert!(domain.grantable(), "{feature:?} tagged into {domain:?}");
        assert!(
            domain.offered().contains(&level),
            "{feature:?}: {domain:?} does not offer {level:?}"
        );
    }
}

#[test]
fn record_clearance_levels_are_live_offered_levels() {
    for domain in Domain::ALL {
        for level in domain.record_levels() {
            assert!(domain.offered().contains(level));
        }
    }
    assert_eq!(
        Domain::Sensitive.record_levels(),
        Domain::Sensitive.offered()
    );
}

#[test]
fn fenced_keys_are_untagged() {
    for f in [
        Feature::EquipmentManage,
        Feature::AiAssist,
        Feature::MailUse,
        Feature::TenantOffboard,
        Feature::Login,
        Feature::EvaluationSubmit,
    ] {
        assert_eq!(tag(f), None, "{f:?} must stay fenced");
    }
}

#[test]
fn normalize_adds_view_and_refuses_what_the_domain_does_not_offer() {
    assert_eq!(
        normalize_levels(Domain::HrBasic, &[Level::Edit]),
        Ok(vec![Level::View, Level::Edit])
    );
    assert_eq!(
        normalize_levels(Domain::Tenant, &[Level::Approve]),
        Ok(vec![Level::Approve])
    );
    assert_eq!(
        normalize_levels(Domain::Bank, &[Level::Approve]),
        Err(CatalogError::LevelNotOffered)
    );
    assert_eq!(
        normalize_levels(Domain::Discipline, &[Level::View]),
        Err(CatalogError::DomainNotGrantable)
    );
    assert_eq!(
        normalize_levels(Domain::Org, &[]),
        Err(CatalogError::LevelsEmpty)
    );
}

/// Asking a colleague is one level: it implies no view of anyone's records.
#[test]
fn a_todo_request_line_is_edit_only_and_carries_the_ask_key() {
    assert_eq!(
        normalize_levels(Domain::TodoRequest, &[Level::Edit]),
        Ok(vec![Level::Edit])
    );
    assert_eq!(
        normalize_levels(Domain::TodoRequest, &[Level::View]),
        Err(CatalogError::LevelNotOffered)
    );
    assert_eq!(
        tag(Feature::TodoAssign),
        Some((Domain::TodoRequest, Level::Edit))
    );
}

#[test]
fn integrity_domain_offers_view_and_approve_and_tags_both_operations() {
    assert_eq!(
        normalize_levels(Domain::Integrity, &[Level::Approve]),
        Ok(vec![Level::View, Level::Approve])
    );
    assert_eq!(
        normalize_levels(Domain::Integrity, &[Level::View]),
        Ok(vec![Level::View])
    );
    assert_eq!(
        tag(Feature::IntegrityFindingsRead),
        Some((Domain::Integrity, Level::View))
    );
    assert_eq!(
        tag(Feature::IntegrityFindingTriage),
        Some((Domain::Integrity, Level::Approve))
    );
}

#[test]
fn wire_names_round_trip() {
    for d in Domain::ALL {
        assert_eq!(Domain::parse(d.as_str()), Ok(d));
    }
    for l in Level::ALL {
        assert_eq!(Level::parse(l.as_str()), Ok(l));
    }
    assert_eq!(Domain::parse("hr"), Err(CatalogError::DomainUnknown));
}

/// governance-17 / governance-04 walk: exit edit confirms an exit (the
/// HR confirmation is the exit, not an approval); only the routed HQ tier is approval.
#[test]
fn the_hr_exit_confirmation_is_an_edit_not_an_approval() {
    use crate::Feature;
    use crate::access::tags::tag;
    assert_eq!(
        tag(Feature::ExitCaseHrConfirm),
        Some((Domain::Exit, Level::Edit))
    );
    assert_eq!(
        tag(Feature::ExitCaseHqConfirm),
        Some((Domain::Exit, Level::Approve))
    );
}

#[test]
fn runtime_settings_read_never_implies_settings_view_or_cross_tenant_access() {
    use crate::access::cedar::AccessSlice;
    use crate::access::tests::{subject, tree};
    let t = tree();
    let slice = AccessSlice::compile(&subject(&t, false, vec![])).expect("compiles");
    for path in [t.tenant(), t.le(t.le_a)] {
        assert!(slice.allows("settings_runtime_read", &path).unwrap());
        assert!(!slice.allows("settings::view", &path).unwrap());
    }
    assert!(
        slice
            .allows("settings_runtime_read", &tree().tenant())
            .is_err()
    );
}

#[test]
fn field_operator_grants_are_independent() {
    assert_eq!(
        tag(Feature::WorkOrderCreate),
        Some((Domain::OrderIntake, Level::Edit))
    );
    assert_eq!(
        tag(Feature::WorkOrderStart),
        Some((Domain::OrderWork, Level::Edit))
    );
    assert_eq!(
        tag(Feature::WorkOrderReadAll),
        Some((Domain::OrderRead, Level::View))
    );
}

#[test]
fn leave_approve_grant_is_independent_of_employee_directory_manage() {
    use crate::access::cedar::AccessSlice;
    use crate::access::model::{HeldGrant, RoleLine};
    use crate::access::tests::{subject, tree};
    use console_kernel_core::BranchScope;
    use uuid::Uuid;

    assert_eq!(
        normalize_levels(Domain::Leave, &[Level::Approve]),
        Ok(vec![Level::Approve])
    );
    assert_eq!(
        normalize_levels(Domain::Leave, &[Level::Edit]),
        Err(CatalogError::LevelNotOffered)
    );
    assert_eq!(
        tag(Feature::LeaveApprove),
        Some((Domain::Leave, Level::Approve))
    );

    let t = tree();
    let leave_grant = HeldGrant {
        grant_id: Uuid::new_v4(),
        role_id: Uuid::new_v4(),
        role_version: 1,
        lines: vec![RoleLine {
            domain: Domain::Leave,
            levels: vec![Level::Approve],
        }],
        scope: t.le(t.le_a),
        branches: BranchScope::All,
    };
    let leave_slice =
        AccessSlice::compile(&subject(&t, false, vec![leave_grant])).expect("compiles");
    assert!(
        leave_slice
            .allows(Feature::LeaveApprove.as_str(), &t.le(t.le_a))
            .unwrap()
    );
    assert!(leave_slice.allows("leave::approve", &t.le(t.le_a)).unwrap());
    assert!(
        !leave_slice
            .allows(Feature::EmployeeDirectoryManage.as_str(), &t.le(t.le_a))
            .unwrap(),
        "leave:approve alone must never grant EmployeeDirectoryManage"
    );

    let hr_grant = HeldGrant {
        grant_id: Uuid::new_v4(),
        role_id: Uuid::new_v4(),
        role_version: 1,
        lines: vec![RoleLine {
            domain: Domain::HrBasic,
            levels: vec![Level::View, Level::Edit],
        }],
        scope: t.le(t.le_a),
        branches: BranchScope::All,
    };
    let hr_slice = AccessSlice::compile(&subject(&t, false, vec![hr_grant])).expect("compiles");
    assert!(
        hr_slice
            .allows(Feature::EmployeeDirectoryManage.as_str(), &t.le(t.le_a))
            .unwrap()
    );
    assert!(
        !hr_slice
            .allows(Feature::LeaveApprove.as_str(), &t.le(t.le_a))
            .unwrap(),
        "hr_basic:edit alone must not imply leave:approve in the catalog"
    );
}

#[test]
fn sensitive_field_categories_and_clearances_default_to_none_assigned() {
    use crate::Principal;
    use crate::access::cedar::AccessSlice;
    use crate::access::tests::{subject, tree};
    use crate::cedar_pbac::{AuthorizationSubject, SubjectFreshness};
    use console_kernel_core::{BranchScope, OrgId, UserId};
    use std::collections::BTreeSet;

    let principal = Principal::new(
        UserId::new(),
        OrgId::one(),
        BTreeSet::new(),
        BranchScope::All,
    );
    let default_subject = AuthorizationSubject::new(principal, SubjectFreshness::default());
    assert!(
        default_subject.clearance_keys.is_empty(),
        "default authorization subject must carry zero sensitive clearance categories"
    );

    let t = tree();
    let default_slice = AccessSlice::compile(&subject(&t, false, vec![])).expect("compiles");
    for level in Domain::Sensitive.offered() {
        let action = action_group(Domain::Sensitive, *level);
        assert!(
            !default_slice.allows(&action, &t.tenant()).unwrap(),
            "default non-ops subject must have no {action} clearance assigned"
        );
    }
}

#[test]
fn an_action_group_parses_only_when_the_catalog_offers_its_level() {
    assert_eq!(
        parse_action_group("pay::approve"),
        Some((Domain::Pay, Level::Approve))
    );
    for refused in [
        "",
        "pay",
        "pay::",
        "::approve",
        "payroll::approve",
        "pay::own",
        "bank::approve",
        "discipline::view",
        "pay::approve::x",
        "Pay::approve",
    ] {
        assert_eq!(parse_action_group(refused), None, "{refused}");
    }
}
