// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use super::*;
use crate::import::detect::tests::sheet;

fn none() -> BTreeMap<String, Option<String>> {
    BTreeMap::new()
}

/// Qualifications are a list: a roster's numbered columns all map to it, found from
/// the field's own label with a running number, and the operator may map several.
#[test]
fn numbered_list_columns_all_map_to_the_list_target() {
    let word = crate::import::classification::employee_import_field_for_target("qualifications")
        .unwrap()
        .aliases[0];
    let (one, two) = (format!("{word}1"), format!("{word} 2"));
    let s = sheet("s", &[&["name", &one, &two], &["Avery", "A", "B"]]);
    let SheetDetection::Mapped { columns, .. } = detect(&s, &none(), None).unwrap() else {
        panic!("mapped");
    };
    let targets: Vec<_> = columns.iter().map(|c| c.target).collect();
    assert_eq!(
        targets,
        [Some("name"), Some("qualifications"), Some("qualifications")]
    );
    let mut operator = SheetMappingRequest {
        header_row: Some(1),
        ..SheetMappingRequest::default()
    };
    for (letter, target) in [
        ("A", "name"),
        ("B", "qualifications"),
        ("C", "qualifications"),
    ] {
        operator.columns.insert(letter.into(), Some(target.into()));
    }
    assert!(detect(&s, &none(), Some(&operator)).is_ok());
}
