// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[test]
fn an_emergency_contact_cell_reads_as_one_unconfirmed_contact() {
    let read = |raw: &str| {
        read_staged("emergency_contacts", raw)
            .map(|v| serde_json::from_str::<serde_json::Value>(&v).unwrap())
    };
    let one = |relation: &str| serde_json::json!([{"name": "Hana Lee", "relation": relation, "phone": "+821012345678", "contact_notified": false}]);
    assert_eq!(read("Hana Lee/SPOUSE/010-1234-5678"), Some(one("SPOUSE")));
    assert_eq!(
        read(" Hana Lee / spouse / 010 1234 5678 "),
        Some(one("SPOUSE"))
    );
    let rules: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json"
    ))
    .unwrap();
    for (code, words) in rules["factValueWords"]["emergency_contact_relation"]
        .as_object()
        .unwrap()
    {
        for word in words.as_array().unwrap() {
            let raw = format!("Hana Lee/{}/010-1234-5678", word.as_str().unwrap());
            assert_eq!(read(&raw), Some(one(code)), "{raw}");
        }
    }
    assert_eq!(
        read("Hana Lee/Neighbour/010-1234-5678"),
        Some(one("OTHER")),
        "an unknown word"
    );
    assert_eq!(
        read("Hana Lee/010-1234-5678"),
        Some(one("OTHER")),
        "no relation"
    );
    assert_eq!(read("Hana Lee/SPOUSE/not a phone"), None);
    assert_eq!(read("Hana Lee"), None);
    assert_eq!(read("/SPOUSE/010-1234-5678"), None, "no name");
}

/// The emergency contact's headers map to the contact alone, never to the employee's own
/// phone, and the catalogue's headers are the shared list the web reads.
#[test]
fn an_emergency_contact_header_is_never_the_employees_phone() {
    use crate::import::classification::{
        allowed_restricted_target, employee_import_field_for_target, restricted_header_target,
    };
    let rules: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json"
    ))
    .unwrap();
    for (target, aliases) in rules["emergencyContactAliases"].as_object().unwrap() {
        let aliases: Vec<&str> = aliases
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();
        for alias in &aliases {
            assert_eq!(
                restricted_header_target(alias),
                (true, Some(target.as_str())),
                "{alias}"
            );
            assert_eq!(
                allowed_restricted_target(alias),
                Some(target.as_str()),
                "{alias}"
            );
        }
        let catalogue: Vec<&str> = (employee_import_field_for_target(target)
            .unwrap()
            .aliases
            .iter())
        .copied()
        .filter(|alias| alias != target)
        .collect();
        assert_eq!(catalogue, aliases);
    }
}
