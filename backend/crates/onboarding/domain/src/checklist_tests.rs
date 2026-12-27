//! Tests of [`super`] (checklist.rs).
use super::*;

#[test]
fn regression_bl013_roles_follow_employees_and_entity_action_names_registration() {
    let c = checklist(&SetupFacts {
        phase_is_setup: true,
        ..SetupFacts::default()
    });
    assert_eq!(c.steps[0].action, "register_legal_entity");
    let keys: Vec<_> = c.steps.iter().map(|s| s.key).collect();
    let at = keys.iter().position(|k| *k == "employees").unwrap();
    assert_eq!(&keys[at + 1..], &["roles", "golive"]);
    assert!(c.steps[at + 1].skippable);
}

/// Structure is asked for where it is used, never required to start (owner): an empty tenant
/// sees the legal entity, workplace and department steps as attention, each with its fix.
#[test]
fn an_empty_tenant_sees_structure_as_attention_with_fixes_and_nothing_required() {
    let f = SetupFacts {
        phase_is_setup: true,
        org_change_approvers: 1,
        org_change_routed: true,
        ..SetupFacts::default()
    };
    let c = checklist(&f);
    let states: Vec<_> = c.steps.iter().map(|s| (s.key, s.state, s.remedy)).collect();
    assert_eq!(states[0], ("entity", StepState::Attention, None));
    assert_eq!(c.steps[0].action, "register_legal_entity");
    assert_eq!(
        states[1],
        (
            "workplace",
            StepState::Attention,
            Some("create_legal_entity")
        )
    );
    assert_eq!(
        states[2],
        ("org", StepState::Attention, Some("create_workplace"))
    );
    // A roster import creates the workplaces it names: the step opens on it.
    assert_eq!(states[5], ("employees", StepState::Todo, None));
    assert_eq!(c.steps[5].action, "import_roster");
    assert_eq!(states[4], ("passkey", StepState::Todo, None));
    // Nothing is done yet: optional steps to look at never count as progress.
    assert_eq!((c.done, c.summary.progress), (0, 0));
    // Only go-live itself is held, by the terms and the access admin.
    let held: Vec<_> = c
        .steps
        .iter()
        .filter(|s| s.state == StepState::Blocked)
        .map(|s| (s.key, s.remedy))
        .collect();
    assert_eq!(held, [("golive", Some("accept_terms"))]);
}

#[test]
fn regression_w10_org_units_and_deferring_people_complete_their_steps() {
    let f = SetupFacts {
        phase_is_setup: true,
        terms_accepted: true,
        entities: 1,
        registrations: 1,
        workplaces: 1,
        org_units: 1,
        org_change_approvers: 1,
        employees_step_deferred: true,
        access_admin_holders: 1,
        ..SetupFacts::default()
    };
    let c = checklist(&f);
    let keys: Vec<_> = c.steps.iter().map(|s| s.key).collect();
    // regression (W10): approval.policy.org_structure = none shows no approval line step.
    assert_eq!(
        keys,
        [
            "entity",
            "workplace",
            "org",
            "passkey",
            "employees",
            "roles",
            "golive"
        ]
    );
    assert_eq!(c.steps[2].state, StepState::Done);
    assert_eq!(c.steps[4].state, StepState::Done);
    assert_eq!(
        c.steps[6].state,
        StepState::Todo,
        "nothing blocks 운영 시작"
    );
}

#[test]
fn regression_governance_20_the_rail_asks_for_a_second_passkey_until_there_are_two() {
    let one = SetupFacts {
        phase_is_setup: true,
        own_passkeys: 1,
        ..SetupFacts::default()
    };
    let c = checklist(&one);
    let step = c.steps.iter().find(|s| s.key == "passkey").unwrap();
    assert_eq!(
        (step.state, step.action, step.group),
        (StepState::Todo, "add_passkey", "operations")
    );
    // company-49: no step for the contact store that does not exist.
    assert!(!c.steps.iter().any(|s| s.key == "people"));
    let two = SetupFacts {
        own_passkeys: 2,
        ..one
    };
    let done = checklist(&two);
    assert_eq!(
        done.steps
            .iter()
            .find(|s| s.key == "passkey")
            .unwrap()
            .state,
        StepState::Done
    );
    assert_eq!(
        done.done,
        c.done + 1,
        "the second passkey counts toward readiness"
    );
    // Asked in every phase: Home keeps it after go-live until two exist.
    let operating = checklist(&SetupFacts {
        phase_is_setup: false,
        ..one
    });
    assert!(
        operating
            .steps
            .iter()
            .any(|s| s.key == "passkey" && s.state == StepState::Todo)
    );
}

// regression (governance-07, worst-case-38): with no contact store the
// step was Attention, which counted as done.
#[test]
fn regression_governance_07_a_security_contact_that_cannot_be_recorded_is_never_counted_done() {
    let base = SetupFacts {
        phase_is_setup: true,
        entities: 1,
        registrations: 1,
        workplaces: 1,
        org_change_approvers: 1,
        ..SetupFacts::default()
    };
    let c = checklist(&base);
    assert!(c.steps.iter().all(|s| s.key != "people"), "{c:?}");
    assert!(
        c.steps
            .iter()
            .all(|s| s.remedy != Some("security_contact_store_pending"))
    );
    assert_eq!(c.total, c.steps.len());
    // Progress counts real completion: a step with something to look at is not done.
    let finished = c
        .steps
        .iter()
        .filter(|s| s.state == StepState::Done)
        .count();
    assert_eq!(c.done, finished);

    let store = SetupFacts {
        security_contact_store_available: true,
        ..base
    };
    let people = |f: &SetupFacts| {
        checklist(f)
            .steps
            .into_iter()
            .find(|s| s.key == "people")
            .map(|s| s.state)
    };
    assert_eq!(people(&store), Some(StepState::Todo));
    assert_eq!(
        people(&SetupFacts {
            security_contact_recorded: true,
            ..store
        }),
        Some(StepState::Done)
    );
}

#[test]
fn a_missing_department_is_attention_and_never_holds_go_live() {
    for org_step_skipped in [false, true] {
        let base = SetupFacts {
            phase_is_setup: true,
            terms_accepted: true,
            entities: 1,
            registrations: 1,
            workplaces: 1,
            access_admin_holders: 1,
            org_change_approvers: 1,
            employees_step_deferred: true,
            org_step_skipped,
            ..SetupFacts::default()
        };

        let zero_org = checklist(&SetupFacts {
            org_units: 0,
            ..base
        });
        let org_step = zero_org.steps.iter().find(|s| s.key == "org").unwrap();
        assert_eq!(
            (org_step.state, org_step.action, org_step.remedy),
            (StepState::Attention, "add_department", None)
        );
        let golive_step = zero_org.steps.iter().find(|s| s.key == "golive").unwrap();
        assert_eq!(
            (golive_step.state, golive_step.remedy),
            (StepState::Todo, None)
        );

        let with_org = checklist(&SetupFacts {
            org_units: 2,
            ..base
        });
        let org_step_ok = with_org.steps.iter().find(|s| s.key == "org").unwrap();
        assert_eq!(org_step_ok.state, StepState::Done);
        assert_eq!(org_step_ok.count, Some(2));
        let golive_ok = with_org.steps.iter().find(|s| s.key == "golive").unwrap();
        assert_eq!(golive_ok.state, StepState::Todo);
    }
}
#[test]
fn company_text_is_placement_work_not_a_separate_setup_step() {
    let f = SetupFacts {
        phase_is_setup: true,
        entities: 1,
        workplaces: 1,
        employees: 1,
        unmapped_assignments: 1,
        ..SetupFacts::default()
    };
    let c = checklist(&f);
    assert_eq!(
        c.steps
            .iter()
            .find(|s| s.key == "employees")
            .unwrap()
            .remedy,
        Some("place_people")
    );
    assert!(!c.steps.iter().any(|s| s.key == "company_names"));
}

#[test]
fn workplace_step_done_even_when_staffed_without_registration() {
    let base = SetupFacts {
        phase_is_setup: true,
        terms_accepted: true,
        entities: 1,
        workplaces: 1,
        entities_without_primary_workplace: 0,
        workplaces_incomplete: 0,
        staffed_workplaces_without_registration: 0,
        ..SetupFacts::default()
    };
    let c = checklist(&base);
    let wp = c.steps.iter().find(|s| s.key == "workplace").unwrap();
    assert_eq!(wp.state, StepState::Done);

    let unreg = SetupFacts {
        staffed_workplaces_without_registration: 1,
        ..base
    };
    let c_unreg = checklist(&unreg);
    let wp_unreg = c_unreg.steps.iter().find(|s| s.key == "workplace").unwrap();
    assert_eq!(wp_unreg.state, StepState::Done);
    assert_eq!(wp_unreg.remedy, None);
    assert_eq!(wp_unreg.count, None);
}

#[test]
fn department_step_names_the_staffed_gap_even_with_an_existing_department() {
    let mut f = SetupFacts {
        phase_is_setup: true,
        workplaces: 1,
        org_units: 1,
        employees: 3,
        people_without_department: 2,
        ..SetupFacts::default()
    };
    let org = |f: &SetupFacts| {
        checklist(f)
            .steps
            .into_iter()
            .find(|s| s.key == "org")
            .unwrap()
    };
    let s = org(&f);
    assert_eq!(
        (s.state, s.remedy, s.count),
        (StepState::Attention, Some("assign_department"), Some(2))
    );
    assert!(!s.skippable);
    f.people_without_department = 0;
    assert_eq!(org(&f).state, StepState::Done);
    f.org_units = 0;
    f.people_without_department = 2;
    let missing = org(&f);
    assert_eq!(
        (missing.state, missing.action, missing.remedy),
        (StepState::Attention, "add_department", None)
    );
}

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
