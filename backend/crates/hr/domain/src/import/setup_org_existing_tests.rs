// SPDX-License-Identifier: LicenseRef-Proprietary
//! A file read beside legal entities and people already on file.

use super::*;

#[test]
fn a_closed_legal_entitys_name_plans_no_open_duplicate() {
    let (mut console, _, _) =
        Console::default().with("Synthetic One Co.", "Head office", "Sales 1");
    console.entities[0].closed = true;
    let rows = [row(
        0,
        "Synthetic One Co.",
        Some("Head office"),
        Some("Sales 1"),
    )];
    let (plan, setup, _) = console.plan(&rows, Uuid::new_v4());
    assert!(setup.is_empty(), "{setup:?}");
    assert_eq!(placed(&plan), [(None, None)]);
}

#[test]
fn a_row_naming_no_legal_entity_is_not_put_in_the_one_on_file_while_another_is_created() {
    let (mut console, at, _) =
        Console::default().with("Synthetic One Co.", "Head office", "Sales 1");
    console
        .company_workplaces
        .insert(SOLE_ENTITY_KEY.into(), vec![at]);
    let blank = [row(0, "", None, None)];
    assert_eq!(
        placed(&console.plan(&blank, Uuid::new_v4()).0),
        [(Some(at), None)]
    );
    let rows = [
        blank[0].clone(),
        row(1, "Synthetic Two Co.", Some("Head office"), None),
    ];
    let (plan, setup, _) = console.plan(&rows, Uuid::new_v4());
    assert_eq!(setup.legal_entities.len(), 1);
    assert_eq!(placed(&plan)[0], (None, None));
}

/// A workplace is planned only for the new people a text places. Then the text means that
/// workplace for the person on file too, whom it was answered to mean another one for.
#[test]
fn a_text_this_run_registers_no_longer_means_what_it_was_answered_with() {
    let (mut console, office, _) = Console::default().with("Acme", "Head office", "Sales");
    let mut known = row(0, "Acme", Some("The tower"), None);
    known.chosen_workplace = Some(office);
    console.people = vec![OnFile {
        id: Uuid::new_v4(),
        name: known.name.clone(),
        name_key: known.name_key.clone(),
        employee_number: known.employee_number.clone(),
        status: "ACTIVE".into(),
        workplace_id: Some(office),
        ..OnFile::default()
    }];
    let new = row(1, "Acme", Some("The tower"), None);
    let run = Uuid::new_v4();
    let named = |rows: &[ImportRow]| {
        let (plan, setup, _) = console.plan(rows, run);
        let fields: Vec<_> = plan[0].deferred.iter().map(|d| d.field).collect();
        (fields.contains(&"workplace"), setup.workplaces.len())
    };
    assert_eq!(named(std::slice::from_ref(&known)), (false, 0));
    assert_eq!(named(&[known, new]), (true, 1));
}
