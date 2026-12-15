// SPDX-License-Identifier: LicenseRef-Proprietary
//! A company value the planner cannot decide on is asked about, never created: several names
//! in one cell (a merged cell's spill) or a person of the file. People and companies are
//! synthetic.

use uuid::Uuid;

use super::tests::{Console, placed, row};

#[test]
fn a_cell_listing_several_names_creates_no_legal_entity_and_is_asked() {
    for list in [
        "Kim Example, Park Example",
        "Kim Example\u{b7}Park Example",
        "Kim Example / Park Example",
        "Kim Example; Park Example",
        "Kim Example\nPark Example",
    ] {
        let rows = [
            row(0, "Synthetic One Co.", None, None),
            row(1, list, None, None),
        ];
        let (plan, setup, queue) = Console::default().plan(&rows, Uuid::new_v4());
        let names: Vec<&str> = (setup.legal_entities.iter())
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(names, ["Synthetic One Co."], "{list:?}");
        let at = placed(&plan);
        assert!(at[0].0.is_some() && at[1].0.is_none(), "{list:?}: {at:?}");
        let asked: Vec<_> = (queue.items.iter())
            .filter(|item| item.value.as_deref() == Some(list))
            .collect();
        assert_eq!(asked.len(), 1, "{list:?}: {:?}", queue.items);
        assert!(!asked[0].blocking);
    }
}

#[test]
fn the_name_of_a_person_in_the_file_creates_no_legal_entity() {
    let mut rows = vec![
        row(0, "Synthetic One Co.", None, None),
        row(1, "Synthetic Person 0", None, None),
    ];
    rows[1].company = "  synthetic person 0 ".into();
    let (plan, setup, _) = Console::default().plan(&rows, Uuid::new_v4());
    assert_eq!(setup.legal_entities.len(), 1);
    assert_eq!(setup.legal_entities[0].name, "Synthetic One Co.");
    assert!(placed(&plan)[1].0.is_none());
}

#[test]
fn a_legal_entity_on_file_still_binds_by_its_registration_number_whatever_the_name_cell() {
    let (mut console, at, _) =
        Console::default().with("Synthetic One Co.", "Head office", "Sales 1");
    console.entities[0].registration_numbers = vec!["0008100009".into()];
    let mut spilled = row(0, "Kim Example, Park Example", None, None);
    spilled.company_brn = Some("000-81-00009".into());
    let (plan, setup, _) = console.plan(&[spilled], Uuid::new_v4());
    assert!(setup.legal_entities.is_empty());
    assert_eq!(placed(&plan)[0].0, Some(at));
}

#[test]
fn a_formal_name_with_a_comma_before_its_corporate_form_is_one_legal_entity() {
    for name in ["Synthetic One Co., Ltd.", "Synthetic One, Inc."] {
        let rows = [row(0, name, None, None)];
        let (_, setup, _) = Console::default().plan(&rows, Uuid::new_v4());
        let names: Vec<&str> = (setup.legal_entities.iter())
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(names, [name]);
    }
}
