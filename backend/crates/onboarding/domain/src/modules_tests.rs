// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_kernel_core::TenantPhase::{Operating, Setup};

#[test]
fn empty_setup_only_readies_modules_without_prerequisites() {
    let modules = readiness(&SetupFacts::default(), Setup);
    assert_eq!(
        modules
            .iter()
            .filter(|m| m.ready)
            .map(|m| m.key)
            .collect::<Vec<_>>(),
        ["home", "org", "access", "people"]
    );
}

/// People are registered from the start and land unplaced; placement is asked for where it is
/// needed, so no legal entity or workplace holds the module (owner).
#[test]
fn people_are_ready_with_no_legal_entity_or_workplace() {
    for phase in [Setup, Operating] {
        for (entities, workplaces) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            let modules = readiness(
                &SetupFacts {
                    entities,
                    workplaces,
                    ..SetupFacts::default()
                },
                phase,
            );
            let people = modules.iter().find(|m| m.key == "people").unwrap();
            assert_eq!((people.ready, people.unblock), (true, None), "{phase:?}");
        }
    }
}

#[test]
fn operating_modules_need_operations_and_current_employees() {
    for (phase, employees, remedy) in [
        (Setup, 1, Some("open_go_live_preview")),
        (Operating, 0, Some("register_employee")),
        (Operating, 1, None),
    ] {
        let modules = readiness(
            &SetupFacts {
                entities: 1,
                workplaces: 1,
                employees,
                employees_starting_later: 1,
                ..SetupFacts::default()
            },
            phase,
        );
        for key in ["exits", "statutory"] {
            let module = modules.iter().find(|m| m.key == key).unwrap();
            assert_eq!(module.ready, remedy.is_none(), "{key}");
            assert_eq!(module.unblock, remedy, "{key}");
        }
    }
}

#[test]
fn attendance_is_configurable_before_go_live_once_people_can_be_placed() {
    for (phase, entities, workplaces, employees, remedy) in [
        (Setup, 0, 1, 1, Some("create_legal_entity")),
        (Setup, 1, 0, 1, Some("create_workplace")),
        (Setup, 1, 1, 0, Some("register_employee")),
        (Setup, 1, 1, 1, None),
        (Operating, 1, 1, 0, Some("register_employee")),
        (Operating, 1, 1, 1, None),
    ] {
        let modules = readiness(
            &SetupFacts {
                entities,
                workplaces,
                employees,
                ..SetupFacts::default()
            },
            phase,
        );
        let attendance = modules.iter().find(|m| m.key == "attendance").unwrap();
        assert_eq!(attendance.ready, remedy.is_none(), "{phase:?}");
        assert_eq!(attendance.unblock, remedy, "{phase:?}");
    }
}
