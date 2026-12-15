// SPDX-License-Identifier: LicenseRef-Proprietary
//! A department cell is read within the row's own workplace: its name alone never moves people
//! into another workplace's department. People and companies are synthetic.

use uuid::Uuid;

use super::SetupOrg;
use super::tests::{Console, placed, row};

fn site(setup: &SetupOrg, name: &str) -> Uuid {
    (setup.workplaces.iter())
        .find(|w| w.name == name)
        .unwrap_or_else(|| panic!("no planned workplace {name}"))
        .id
}

/// A department cell naming the row's own workplace is that workplace (the site level), also once
/// another workplace's rows plan a department of that name: the second reading never moves the
/// row's people into the other workplace's department, nor refuses them as a conflict.
#[test]
fn a_department_cell_naming_its_own_workplace_stays_at_that_workplace() {
    let rows = vec![
        row(
            0,
            "Synthetic One Co.",
            Some("North office"),
            Some("North office"),
        ),
        row(
            1,
            "Synthetic One Co.",
            Some("South plant"),
            Some("North office"),
        ),
        row(
            2,
            "Synthetic One Co.",
            Some("North office"),
            Some("North office"),
        ),
    ];
    let (plan, setup, queue) = Console::default().plan(&rows, Uuid::new_v4());
    let refused: Vec<_> = plan.iter().filter_map(|r| r.refusal_code).collect();
    assert!(refused.is_empty(), "{refused:?}");
    assert!(queue.items.is_empty(), "{:?}", queue.items);
    let (north, south) = (site(&setup, "North office"), site(&setup, "South plant"));
    let at = placed(&plan);
    assert_eq!(at[0], (Some(north), None));
    assert_eq!(at[2], (Some(north), None));
    assert_eq!(at[1].0, Some(south));
    let team = setup.departments.iter().find(|d| Some(d.id) == at[1].1);
    assert_eq!(
        team.map(|d| (d.workplace_id, d.name.as_str())),
        Some((south, "North office"))
    );
}

/// One department name under two workplaces of one legal entity is two departments, each at its own workplace.
#[test]
fn one_department_name_under_two_workplaces_is_two_departments() {
    let rows = vec![
        row(0, "Synthetic One Co.", Some("North office"), Some("Sales")),
        row(1, "Synthetic One Co.", Some("South plant"), Some("Sales")),
    ];
    let (plan, setup, queue) = Console::default().plan(&rows, Uuid::new_v4());
    assert!(plan.iter().all(|r| r.refusal_code.is_none()));
    assert!(queue.items.is_empty(), "{:?}", queue.items);
    let at = placed(&plan);
    assert_eq!(at[0].0, Some(site(&setup, "North office")));
    assert_eq!(at[1].0, Some(site(&setup, "South plant")));
    assert_ne!(at[0].1, at[1].1);
    assert!(at.iter().all(|(_, unit)| unit.is_some()));
}

/// In setup a department text is read within the row's own workplace: a department of that name
/// only another workplace has (on file here) is never a conflict that holds the row back; the
/// row's workplace gets a department of its own.
#[test]
fn in_setup_a_department_only_another_workplace_has_is_created_at_the_rows_own() {
    let (console, north, sales) =
        Console::default().with("Synthetic One Co.", "North office", "Sales");
    let rows = vec![
        row(0, "Synthetic One Co.", Some("North office"), Some("Sales")),
        row(1, "Synthetic One Co.", Some("South plant"), Some("Sales")),
    ];
    let (plan, setup, _) = console.plan(&rows, Uuid::new_v4());
    let refused: Vec<_> = plan.iter().filter_map(|r| r.refusal_code).collect();
    assert!(refused.is_empty(), "{refused:?}");
    let at = placed(&plan);
    assert_eq!(at[0], (Some(north), Some(sales)));
    let south = site(&setup, "South plant");
    assert_eq!(at[1].0, Some(south));
    let team = setup.departments.iter().find(|d| Some(d.id) == at[1].1);
    assert_eq!(
        team.map(|d| (d.workplace_id, d.name.as_str())),
        Some((south, "Sales"))
    );
}

/// A company-level department (placed under no workplace) is no other workplace's: rows naming
/// it at two workplaces both join it, and setup plans no team of that name.
#[test]
fn in_setup_a_company_level_department_is_joined_from_every_workplace() {
    let (console, north, _) = Console::default().with("Synthetic One Co.", "North office", "Sales");
    let (console, hr) = console.with_company_team("HR");
    let rows = vec![
        row(0, "Synthetic One Co.", Some("North office"), Some("HR")),
        row(1, "Synthetic One Co.", Some("South plant"), Some("HR")),
    ];
    let (plan, setup, _) = console.plan(&rows, Uuid::new_v4());
    let refused: Vec<_> = plan.iter().filter_map(|r| r.refusal_code).collect();
    assert!(refused.is_empty(), "{refused:?}");
    let south = site(&setup, "South plant");
    assert_eq!(
        placed(&plan),
        [(Some(north), Some(hr)), (Some(south), Some(hr))]
    );
    assert!(
        setup.departments.iter().all(|d| d.name != "HR"),
        "{:?}",
        setup.departments
    );
}
