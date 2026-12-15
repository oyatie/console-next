// SPDX-License-Identifier: LicenseRef-Proprietary
//! In setup a department the file spells with other inner spacing or width is the same
//! department, on file or new: the import creates no second one beside it. People and
//! companies are synthetic.

use uuid::Uuid;

use super::tests::{Console, placed, row};

#[test]
fn a_department_spelled_with_other_inner_spacing_is_the_one_on_file() {
    let (console, at, team) =
        Console::default().with("Synthetic One Co.", "Head office", "Sales 1");
    let rows: Vec<_> = (["Sales1", "Sales  1", "Sales\u{3000}1"].iter().enumerate())
        .map(|(n, spelling)| row(n, "Synthetic One Co.", Some("Head office"), Some(spelling)))
        .collect();
    let (plan, setup, queue) = console.plan(&rows, Uuid::new_v4());
    assert_eq!(queue.items.len(), 0, "{:?}", queue.items);
    assert!(setup.departments.is_empty(), "{setup:?}");
    assert_eq!(placed(&plan), [(Some(at), Some(team)); 3]);
}

#[test]
fn spellings_of_one_new_department_create_one_under_the_first_spelling() {
    let (console, at, _) =
        Console::default().with("Synthetic One Co.", "Head office", "People team");
    let spellings = [
        "Sales division > Sales 1",
        "Sales  division>Sales1",
        "Sales\u{3000}division \u{203a} Sales 1",
    ];
    let rows: Vec<_> = (spellings.iter().enumerate())
        .map(|(n, spelling)| row(n, "Synthetic One Co.", Some("Head office"), Some(spelling)))
        .collect();
    let (plan, setup, queue) = console.plan(&rows, Uuid::new_v4());
    assert_eq!(queue.items.len(), 0, "{:?}", queue.items);
    let [division, team] = &setup.departments[..] else {
        panic!("{setup:?}")
    };
    assert_eq!(
        (division.name.as_str(), team.name.as_str()),
        ("Sales division", "Sales 1")
    );
    assert_eq!(placed(&plan), [(Some(at), Some(team.id)); 3]);
}

#[test]
fn a_slash_is_part_of_one_department_name() {
    let (console, at, _) =
        Console::default().with("Synthetic One Co.", "Head office", "People team");
    let rows = [row(
        0,
        "Synthetic One Co.",
        Some("Head office"),
        Some("R/D"),
    )];
    let (_, setup, _) = console.plan(&rows, Uuid::new_v4());
    let names: Vec<_> = setup
        .departments
        .iter()
        .map(|d| (d.name.as_str(), d.workplace_id))
        .collect();
    assert_eq!(names, [("R/D", at)]);
}
