// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// Logins are offered once somebody is registered, and never hold go-live.
#[test]
fn employee_logins_are_an_offer_that_never_holds_go_live() {
    let ready = SetupFacts {
        phase_is_setup: true,
        terms_accepted: true,
        access_admin_holders: 1,
        employees: 3,
        people_not_signed_in: Some(2),
        ..SetupFacts::default()
    };
    let state = |f: &SetupFacts, key: &str| {
        (checklist(f).steps.into_iter())
            .find(|s| s.key == key)
            .map(|s| (s.state, s.remedy, s.count))
    };
    assert_eq!(
        state(&ready, "logins"),
        Some((StepState::Attention, Some("hand_out_logins"), Some(2)))
    );
    assert_eq!(
        state(&ready, "golive").map(|s| s.0),
        Some(StepState::Todo),
        "two people without a login do not hold it"
    );
    let all_in = SetupFacts {
        people_not_signed_in: Some(0),
        ..ready
    };
    assert_eq!(
        state(&all_in, "logins"),
        Some((StepState::Done, None, None))
    );
    // Nobody registered yet, or a reader who sees only part of the staff: no line at all.
    for (employees, people_not_signed_in) in [(0, Some(0)), (3, None)] {
        let f = SetupFacts {
            employees,
            people_not_signed_in,
            ..ready
        };
        assert_eq!(state(&f, "logins"), None);
    }
}
