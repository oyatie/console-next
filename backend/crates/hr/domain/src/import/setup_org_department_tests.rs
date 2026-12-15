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

/// The department reasons a queue asks about.
fn unit_reasons(queue: &crate::import::review::ReviewQueue) -> Vec<&'static str> {
    (queue.items.iter())
        .map(|item| item.reason)
        .filter(|reason| reason.starts_with("unit_"))
        .collect()
}

/// A company-level department carries no legal entity, so where the row's entity has a department
/// of that name under another workplace, the entity's own structure comes first: setup creates
/// one at the row's workplace rather than joining a company-level namesake another entity may own.
#[test]
fn in_setup_the_entitys_own_namesake_keeps_a_company_level_one_out() {
    let (console, _, _) = Console::default().with("Synthetic One Co.", "North office", "HR");
    let (console, hr) = console.with_company_team("HR");
    let rows = vec![row(0, "Synthetic One Co.", Some("South plant"), Some("HR"))];
    let (plan, setup, queue) = console.plan(&rows, Uuid::new_v4());
    let south = site(&setup, "South plant");
    let at = placed(&plan);
    assert_eq!(at[0].0, Some(south));
    assert_ne!(at[0].1, Some(hr));
    let team = setup.departments.iter().find(|d| Some(d.id) == at[0].1);
    assert_eq!(
        team.map(|d| (d.workplace_id, d.name.as_str())),
        Some((south, "HR"))
    );
    assert!(unit_reasons(&queue).is_empty(), "{:?}", queue.items);
}

/// Two company-level departments of one name are asked about, never created a third time.
#[test]
fn in_setup_two_company_level_namesakes_are_asked_about() {
    let (console, north, _) = Console::default().with("Synthetic One Co.", "North office", "Sales");
    let (console, _) = console.with_company_team("HR");
    let (console, _) = console.with_company_team("HR");
    let rows = vec![row(
        0,
        "Synthetic One Co.",
        Some("North office"),
        Some("HR"),
    )];
    let (plan, setup, queue) = console.plan(&rows, Uuid::new_v4());
    assert_eq!(placed(&plan), [(Some(north), None)]);
    assert!(setup.departments.iter().all(|d| d.name != "HR"));
    assert!(!unit_reasons(&queue).is_empty(), "{:?}", queue.items);
}

/// In setup, a name two other workplaces have is still a department to create at the row's own.
#[test]
fn in_setup_a_name_two_other_workplaces_have_is_created_at_the_rows_own() {
    let (console, _, _) = Console::default().with("Synthetic One Co.", "North office", "Sales");
    let (console, _, _) = console.also("East office", "Sales");
    let rows = vec![row(
        0,
        "Synthetic One Co.",
        Some("South plant"),
        Some("Sales"),
    )];
    let (plan, setup, _) = console.plan(&rows, Uuid::new_v4());
    let south = site(&setup, "South plant");
    let team = setup
        .departments
        .iter()
        .find(|d| Some(d.id) == placed(&plan)[0].1);
    assert_eq!(
        team.map(|d| (d.workplace_id, d.name.as_str())),
        Some((south, "Sales"))
    );
}

/// Another legal entity's workplace of the same name does not stop a cell naming the row's own
/// workplace from being read as that workplace.
#[test]
fn in_setup_a_cell_naming_its_workplace_is_read_as_it_beside_another_entitys_namesake() {
    let (console, head, _) = Console::default().with("Synthetic One Co.", "Head office", "Sales");
    let (console, _, _) = console.also("Plant", "Head office");
    let (console, _, _) = console.with("Synthetic Two Co.", "Head office", "Ops");
    let rows = vec![row(
        0,
        "Synthetic One Co.",
        Some("Head office"),
        Some("Head office"),
    )];
    let (plan, setup, _) = console.plan(&rows, Uuid::new_v4());
    assert_eq!(placed(&plan)[0], (Some(head), None));
    assert!(
        (setup.departments.iter()).all(|d| d.workplace_id != head || d.name != "Head office"),
        "{:?}",
        setup.departments
    );
}

/// After go-live, a cell naming the row's own workplace while another workplace has a
/// department of that name is refused as before, for the operator to answer.
#[test]
fn after_go_live_a_cell_naming_its_workplace_beside_a_namesake_is_still_a_conflict() {
    let (console, _, _) = Console::default().with("Synthetic One Co.", "North office", "Sales");
    let (console, _, _) = console.also("South plant", "North office");
    let console = console.operating();
    let rows = vec![row(
        0,
        "Synthetic One Co.",
        Some("North office"),
        Some("North office"),
    )];
    let (plan, _, _) = console.plan(&rows, Uuid::new_v4());
    assert_eq!(plan[0].refusal_code, Some("workplace_conflict"));
}

/// A department this setup run plans under a workplace does not turn rows that joined a
/// company-level namesake in the first pass away from it in the second.
#[test]
fn in_setup_a_department_planned_in_the_same_run_keeps_rows_on_the_company_level_one() {
    let (console, north, _) = Console::default().with("Synthetic One Co.", "North office", "Sales");
    let (console, south, _) = console.also("South plant", "Ops");
    let (console, hr) = console.with_company_team("HR");
    let rows = vec![
        row(0, "Synthetic One Co.", Some("North office"), Some("HR")),
        row(
            1,
            "Synthetic One Co.",
            Some("South plant"),
            Some("Ops > HR"),
        ),
    ];
    let (plan, setup, queue) = console.plan(&rows, Uuid::new_v4());
    let at = placed(&plan);
    assert_eq!(at[0], (Some(north), Some(hr)));
    let team = setup.departments.iter().find(|d| Some(d.id) == at[1].1);
    assert_eq!(
        team.map(|d| (d.workplace_id, d.name.as_str())),
        Some((south, "HR"))
    );
    assert!(unit_reasons(&queue).is_empty(), "{:?}", queue.items);
}

/// An answer picking a company-level department is kept even where the row's legal entity has
/// a namesake under another workplace: the answer settles whose department it is.
#[test]
fn in_setup_an_answer_naming_a_company_level_department_is_kept() {
    let (console, _, _) = Console::default().with("Synthetic One Co.", "North office", "HR");
    let (console, south, _) = console.also("South plant", "Ops");
    let (console, hr) = console.with_company_team("HR");
    let rows = vec![row(0, "Synthetic One Co.", Some("South plant"), Some("HR"))];
    let mut answers = crate::import::plan::Decisions::default();
    let key = crate::import::names::answer_key(&rows[0], "HR", true);
    answers.unit_map.insert(key, Some(hr));
    let (plan, setup, _) = console.plan_answered(&rows, Uuid::new_v4(), &answers);
    assert_eq!(placed(&plan), [(Some(south), Some(hr))]);
    assert!(setup.departments.is_empty(), "{setup:?}");
}

/// A row naming no workplace keeps the company-level department the first pass read, even after
/// this run plans one of that name under a workplace for another row.
#[test]
fn in_setup_a_row_with_no_workplace_keeps_the_company_level_department() {
    let (console, _, _) = Console::default().with("Synthetic One Co.", "North office", "Sales");
    let (console, south, _) = console.also("South plant", "Ops");
    let (console, hr) = console.with_company_team("HR");
    let rows = vec![
        row(
            0,
            "Synthetic One Co.",
            Some("South plant"),
            Some("Ops > HR"),
        ),
        row(1, "Synthetic One Co.", None, Some("HR")),
    ];
    let (plan, _, _) = console.plan(&rows, Uuid::new_v4());
    let at = placed(&plan);
    assert_eq!(at[1].1, Some(hr), "{at:?}");
    assert_ne!(at[1].0, Some(south));
}

/// An answer picking a company-level department is kept even where the row's own workplace has
/// a department of that name.
#[test]
fn in_setup_an_answer_naming_a_company_level_department_beats_the_workplaces_namesake() {
    let (console, _, _) = Console::default().with("Synthetic One Co.", "North office", "Sales");
    let (console, south, _) = console.also("South plant", "HR");
    let (console, hr) = console.with_company_team("HR");
    let rows = vec![row(0, "Synthetic One Co.", Some("South plant"), Some("HR"))];
    let mut answers = crate::import::plan::Decisions::default();
    let key = crate::import::names::answer_key(&rows[0], "HR", true);
    answers.unit_map.insert(key, Some(hr));
    let (plan, _, _) = console.plan_answered(&rows, Uuid::new_v4(), &answers);
    assert_eq!(placed(&plan), [(Some(south), Some(hr))]);
}

/// A new team path under a known workplace is created there only.
#[test]
fn a_new_team_under_a_known_workplace_is_created_there_only() {
    let (console, at, _) =
        Console::default().with("Synthetic One Co.", "Head office", "People team");
    let rows = [row(
        0,
        "Synthetic One Co.",
        Some("Head office"),
        Some("Sales division > Sales 1"),
    )];
    let (plan, setup, queue) = console.plan(&rows, Uuid::new_v4());
    assert_eq!(queue.items.len(), 0, "{:?}", queue.items);
    assert!(setup.legal_entities.is_empty() && setup.workplaces.is_empty());
    let [division, team] = &setup.departments[..] else {
        panic!("{setup:?}")
    };
    assert_eq!(
        (division.parent_id, team.parent_id),
        (None, Some(division.id))
    );
    assert!(setup.departments.iter().all(|d| d.workplace_id == at));
    assert_eq!(placed(&plan), [(Some(at), Some(team.id))]);
}
