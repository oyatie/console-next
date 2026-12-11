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
