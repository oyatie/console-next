// SPDX-License-Identifier: LicenseRef-Proprietary
//! Tests of [`super`] (preview.rs): structure gaps, people with no legal entity among them.
use super::tests::ready;
use super::*;

/// Payroll leaves out a person with no legal entity and says how many (owner): go-live lists
/// them with their fix and never waits on them, in the preview or in the decision.
#[test]
fn an_employee_with_no_legal_entity_is_a_go_live_warning_not_a_refusal() {
    let f = SetupFacts {
        entity_unknown_people: 3,
        ..ready()
    };
    let p = preview(&f, &Records::new());
    let line = p
        .warnings
        .iter()
        .find(|w| w.code == "entity_unknown_people")
        .unwrap();
    assert_eq!((line.count, line.remedy), (Some(3), Some("place_people")));
    assert!(p.blockers.is_empty(), "{:?}", p.blockers);
    assert!(backstop(&f, true, true, true, true).is_empty());
}

/// Structure is asked for where it is used, never at go-live (owner): a tenant with its terms
/// accepted and an access admin starts, and every structure gap is listed with its count and fix.
#[test]
fn structure_gaps_are_warnings_and_go_live_needs_only_terms_and_an_access_admin() {
    let bare = SetupFacts {
        phase_is_setup: true,
        terms_accepted: true,
        access_admin_holders: 1,
        ..SetupFacts::default()
    };
    let p = preview(&bare, &Records::new());
    assert!(p.blockers.is_empty(), "{:?}", p.blockers);
    assert!(backstop(&bare, true, true, false, true).is_empty());
    for line in [
        item("no_legal_entity", 0, "create_legal_entity"),
        item("no_department", 0, "add_department"),
    ] {
        assert!(p.warnings.contains(&line), "{line:?}");
    }
    let gaps = SetupFacts {
        entities: 2,
        entities_needing_confirmation: 1,
        entities_without_registration: 1,
        registrations_needing_confirmation: 1,
        entities_without_primary_workplace: 1,
        workplaces_incomplete: 1,
        entity_unknown_people: 3,
        ..bare
    };
    let p = preview(&gaps, &Records::new());
    assert!(p.blockers.is_empty(), "{:?}", p.blockers);
    assert!(backstop(&gaps, true, true, false, true).is_empty());
    for line in [
        item("entity_needs_confirmation", 1, "confirm_legal_entity"),
        item("entity_without_registration", 1, "add_registration"),
        item("registration_needs_confirmation", 1, "confirm_registration"),
        item("no_workplace", 0, "create_workplace"),
        item("no_primary_workplace", 1, "set_primary_workplace"),
        item("workplace_incomplete", 1, "complete_workplace"),
        item("no_department", 0, "add_department"),
        item("entity_unknown_people", 3, "place_people"),
    ] {
        assert!(p.warnings.contains(&line), "{line:?}");
    }
}
