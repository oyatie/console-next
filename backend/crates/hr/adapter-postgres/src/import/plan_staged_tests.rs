// SPDX-License-Identifier: LicenseRef-Proprietary
use serde_json::json;
use sqlx::types::Json;

use super::{Contact, OnRecord};

fn on_record() -> OnRecord {
    let contact = |name: &str, relation: &str, phone: &str| Contact {
        name: name.into(),
        relation: relation.into(),
        phone: phone.into(),
    };
    OnRecord {
        id: uuid::Uuid::nil(),
        personal_email: Some("Tess.Park@example.com".into()),
        register_note: Some("Prefers days".into()),
        address: Some(vec![
            "1-2 First-ro, Seoul, Building 101 Unit 3 (Old Town)".into(),
            "1-2 First-ro, Seoul, Building 101 Unit 3".into(),
        ]),
        contacts: Some(Json(vec![
            contact("Hana Lee", "SPOUSE", "+821012345678"),
            contact("Jin Park", "PARENT", "+821099990000"),
        ])),
    }
}

fn contact(name: &str, relation: &str, phone: &str) -> String {
    json!([{"name": name, "relation": relation, "phone": phone, "contact_notified": false}])
        .to_string()
}

/// The staff list's own export, uploaded again, says nothing new.
#[test]
fn what_the_record_says_already_is_told_from_what_it_does_not() {
    let address = |line: &str| json!({"road_addr_part1": line, "si_nm": "x"}).to_string();
    for (field, to, same) in [
        ("personal_email", "tess.park@example.com".to_owned(), true),
        ("personal_email", "tess.pak@example.com".to_owned(), false),
        ("register_note", "Prefers days".to_owned(), true),
        ("register_note", "Prefers nights".to_owned(), false),
        (
            "address",
            address("1-2 First-ro, Seoul, Building 101 Unit 3 (Old Town)"),
            true,
        ),
        (
            "address",
            address("1-2 First-ro, Seoul Building 101 Unit 3"),
            true,
        ),
        (
            "address",
            address("12 First-ro, Seoul, Building 101 Unit 3"),
            false,
        ),
        ("address", address("1-2 First-ro, Seoul"), false),
        (
            "emergency_contacts",
            contact("Jin Park", "PARENT", "+821099990000"),
            true,
        ),
        (
            "emergency_contacts",
            contact("Jin Park", "OTHER", "+821099990000"),
            true,
        ),
        (
            "emergency_contacts",
            contact("Jin Park", "SIBLING", "+821099990000"),
            false,
        ),
        (
            "emergency_contacts",
            contact("Jin Park", "PARENT", "+821099990001"),
            false,
        ),
    ] {
        assert_eq!(on_record().says(field, &to), Some(same), "{field} {to}");
    }
}

#[test]
fn an_empty_record_says_nothing_of_any_of_them() {
    let empty = OnRecord {
        id: uuid::Uuid::nil(),
        personal_email: None,
        register_note: None,
        address: None,
        contacts: None,
    };
    for field in console_hr_domain::import::facts::STAGED_FACTS {
        assert_eq!(empty.says(field, "x"), None, "{field}");
    }
}
