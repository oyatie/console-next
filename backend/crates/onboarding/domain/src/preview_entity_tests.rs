// SPDX-License-Identifier: LicenseRef-Proprietary
//! Tests of [`super`] (preview.rs): people with no legal entity.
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
