// SPDX-License-Identifier: LicenseRef-Proprietary
//! Tests of [`super`] (preview.rs): the legal-entity blocker.
use super::tests::ready;
use super::*;

/// Payroll leaves out a person with no legal entity, so go-live waits for one (owner); the
/// decision itself refuses it, not only the screen.
#[test]
fn an_employee_with_no_legal_entity_blocks_go_live_and_the_decision() {
    let f = SetupFacts {
        entity_unknown_people: 3,
        ..ready()
    };
    let p = preview(&f, &Records::new());
    let line = p
        .blockers
        .iter()
        .find(|b| b.code == "entity_unknown_people")
        .unwrap();
    assert_eq!((line.count, line.remedy), (Some(3), Some("place_people")));
    assert!(!p.warnings.iter().any(|w| w.code == "entity_unknown_people"));
    assert!(backstop(&f, true, true, false, true).contains(&"entity_unknown_people"));
    assert!(!backstop(&ready(), true, true, false, true).contains(&"entity_unknown_people"));
}
