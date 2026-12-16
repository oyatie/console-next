//! Personal details extras (MR-34, lane EMP-FACTS): name in Chinese characters
//! and English name, nationality, personal email, emergency contact, photo
//! and group hire date.
//!
//! They change only through the MR-8 correction path
//! (`PATCH /employees/{id}`, its BW-17 request, the bulk profile), one
//! `employee_corrections` row per item: `corrections` calls [`normalize`],
//! [`store::check_in_tx`] and [`store::write_in_tx`]. A photo is uploaded
//! first ([`photo`]: issue a presigned PUT, then confirm), and its upload id
//! is the correction value.
//!
//! A normalized value is text the same function accepts again (a filed
//! request stores it and the decision re-normalizes it); `None` clears the
//! item back to not entered; the emergency contact list is its JSON.

//! Every write must use the governed correction paths, with routing facts from the caller.
//! A shortcut that supplied its own second-person routing must stay unavailable.
//!
//! ```compile_fail
//! use console_hr_adapter_postgres::HrService;
//! let _ = HrService::record_emergency_contacts;
//! ```

pub mod photo;
pub mod read;
mod roster;
mod row;
pub(crate) mod store;

pub(crate) use roster::check as check_roster;

use console_hr_domain::personal::{
    EmergencyContactInput, PERSONAL_DATE_FIELDS, PERSONAL_FIELDS, normalize_coded,
    normalize_emergency_contacts, normalize_name_en, normalize_name_hanja, normalize_nationality,
    normalize_qualifications, normalize_residence_status,
};
use console_hr_domain::profile::facts::normalize_email;
use console_hr_domain::text::parse_yyyy_mm_dd;
use serde_json::Value;
use uuid::Uuid;

use crate::HrError;
use crate::directory::normalize::normalize_phone_e164;

/// Whether `field` is an item this module stores.
#[must_use]
pub fn is_personal_field(field: &str) -> bool {
    PERSONAL_FIELDS.contains(&field)
}

/// The stored text of one item; `None` clears it (not entered).
pub fn normalize(field: &str, value: &Value) -> Result<Option<String>, HrError> {
    if field == "emergency_contacts" {
        return emergency_contacts(value);
    }
    if field == "qualifications" {
        return qualifications(value);
    }
    if field == "bank_account_registered" {
        return match value {
            Value::Bool(flag) => Ok(Some(if *flag { "true" } else { "false" }.to_owned())),
            Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
                "true" => Ok(Some("true".to_owned())),
                "false" => Ok(Some("false".to_owned())),
                _ => Err(HrError::validation(
                    "changes.bank_account_registered must be a boolean",
                )),
            },
            _ => Err(HrError::validation(
                "changes.bank_account_registered must be a boolean",
            )),
        };
    }
    let text = match value {
        Value::Null => return Ok(None),
        Value::String(text) => text.as_str(),
        _ => {
            return Err(HrError::validation(format!(
                "changes.{field} must be a string or null"
            )));
        }
    };
    let kernel = HrError::from_kernel;
    match field {
        "name_hanja" => normalize_name_hanja(text).map_err(kernel),
        "name_en" => normalize_name_en(text).map_err(kernel),
        "nationality" => normalize_nationality(text).map_err(kernel),
        "personal_email" => match text.trim() {
            "" => Ok(None),
            raw => normalize_email(raw, field).map(Some).map_err(kernel),
        },
        "photo" => match text.trim() {
            "" => Ok(None),
            raw => Uuid::parse_str(raw)
                .map(|id| Some(id.to_string()))
                .map_err(|_| HrError::validation("changes.photo must be a photo upload id")),
        },
        "residence_status" => normalize_residence_status(text).map_err(kernel),
        "leave_settlement_basis" | "work_arrangement" => {
            normalize_coded(field, text).map_err(kernel)
        }
        date if date == "group_service_start_date" || PERSONAL_DATE_FIELDS.contains(&date) => {
            match text.trim() {
                "" => Ok(None),
                // The store keeps days from 1900 on; an earlier one is refused here, not by the table.
                raw => parse_yyyy_mm_dd(raw)
                    .ok()
                    .filter(|day| date == "group_service_start_date" || day.year() >= 1900)
                    .map(|day| Some(day.to_string()))
                    .ok_or_else(|| {
                        HrError::validation(format!("{date} must be a YYYY-MM-DD date"))
                    }),
            }
        }
        other => Err(HrError::validation(format!(
            "{other} is not a personal item"
        ))),
    }
}

/// The emergency contact list as JSON, phones in E.164; an empty list clears it.
fn emergency_contacts(value: &Value) -> Result<Option<String>, HrError> {
    let value = match value {
        Value::Null => return Ok(None),
        Value::String(text) if text.trim().is_empty() => return Ok(None),
        Value::String(text) => serde_json::from_str(text).map_err(|_| shape())?,
        other => other.clone(),
    };
    let rows: Vec<EmergencyContactInput> =
        serde_json::from_value(value.clone()).map_err(|_| shape())?;
    let mut rows = normalize_emergency_contacts(rows).map_err(HrError::from_kernel)?;
    if rows.is_empty() {
        return Ok(None);
    }
    for row in &mut rows {
        row.phone = normalize_phone_e164(std::mem::take(&mut row.phone))?;
    }
    // Preserve omission until the locked write can resolve the released client's evidence.
    let rows: Vec<Value> = rows
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let mut contact =
                serde_json::json!({"name": row.name, "relation": row.relation, "phone": row.phone});
            if value[index].get("contact_notified").is_some() {
                contact["contact_notified"] = serde_json::json!(row.contact_notified);
            }
            contact
        })
        .collect();
    serde_json::to_string(&rows)
        .map(Some)
        .map_err(|_| HrError::validation("changes.emergency_contacts could not be stored"))
}

/// The qualification names as a JSON list; a list or its JSON text (a filed
/// request), or one name; an empty list clears the item.
fn qualifications(value: &Value) -> Result<Option<String>, HrError> {
    let names: Vec<String> = match value {
        Value::Null => return Ok(None),
        Value::String(text) if text.trim_start().starts_with('[') => serde_json::from_str(text)
            .map_err(|_| HrError::validation("changes.qualifications must be a list of names"))?,
        Value::String(text) => vec![text.clone()],
        other => serde_json::from_value(other.clone())
            .map_err(|_| HrError::validation("changes.qualifications must be a list of names"))?,
    };
    let names = normalize_qualifications(names).map_err(HrError::from_kernel)?;
    if names.is_empty() {
        return Ok(None);
    }
    serde_json::to_string(&names)
        .map(Some)
        .map_err(|_| HrError::validation("changes.qualifications could not be stored"))
}

fn shape() -> HrError {
    HrError::validation(
        "changes.emergency_contacts must be a list of {name, relation, phone} (relation: SPOUSE, PARENT, CHILD, SIBLING, RELATIVE or OTHER)",
    )
}

/// The ledger value of a stored text: JSON null for not entered, the emergency
/// contact list as JSON, any other item as a string.
#[must_use]
pub fn ledger_value(field: &str, stored: Option<&str>) -> Value {
    match (field, stored) {
        (_, None) => Value::Null,
        ("emergency_contacts" | "qualifications", Some(json)) => {
            serde_json::from_str(json).unwrap_or(Value::Null)
        }
        ("bank_account_registered", Some("true")) => serde_json::json!(true),
        ("bank_account_registered", Some("false")) => serde_json::json!(false),
        (_, Some(text)) => Value::String(text.to_owned()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn items_are_stored_in_one_form_that_normalizes_again() {
        let norm = |field: &str, value: Value| normalize(field, &value).unwrap();
        assert_eq!(norm("nationality", json!("vn")), Some("VN".into()));
        assert_eq!(
            norm("personal_email", json!(" Me@Example.COM ")),
            Some("Me@example.com".into())
        );
        assert_eq!(norm("personal_email", json!("")), None);
        assert_eq!(
            norm("group_service_start_date", json!("2019-01-02")),
            Some("2019-01-02".into())
        );
        let contacts = norm(
            "emergency_contacts",
            json!([{ "name": "이하나", "relation": "SPOUSE", "phone": "010-1234-5678", "contact_notified": true }]),
        )
        .unwrap();
        assert_eq!(
            ledger_value("emergency_contacts", Some(&contacts)),
            json!([{ "name": "이하나", "relation": "SPOUSE", "phone": "+821012345678", "contact_notified": true }])
        );
        assert_eq!(
            norm("emergency_contacts", Value::String(contacts.clone())),
            Some(contacts),
            "a filed request's stored text is accepted again"
        );
        assert_eq!(norm("emergency_contacts", json!([])), None);
        assert_eq!(norm("photo", Value::Null), None);
        assert_eq!(norm("residence_status", json!("e-9")), Some("E-9".into()));
        assert_eq!(
            norm("first_hire_date", json!("2015-03-02")),
            Some("2015-03-02".into())
        );
        assert_eq!(
            norm("leave_settlement_basis", json!("fiscal_year")),
            Some("FISCAL_YEAR".into())
        );
        let names = norm(
            "qualifications",
            json!([" Electrician", "Electrician", "Welder"]),
        )
        .unwrap();
        assert_eq!(
            ledger_value("qualifications", Some(&names)),
            json!(["Electrician", "Welder"])
        );
        assert_eq!(
            norm("qualifications", Value::String(names.clone())),
            Some(names),
            "a filed request's stored text is accepted again"
        );
        assert_eq!(norm("qualifications", json!([])), None);
    }

    #[test]
    fn malformed_contacts_keep_the_frozen_shape_message() {
        let err = normalize("emergency_contacts", &json!({"name": "wrong shape"})).unwrap_err();
        assert_eq!(
            err.message,
            "changes.emergency_contacts must be a list of {name, relation, phone} (relation: SPOUSE, PARENT, CHILD, SIBLING, RELATIVE or OTHER)"
        );
    }

    #[test]
    fn bad_values_are_422() {
        for (field, value) in [
            ("name_en", json!("김하늘")),
            ("nationality", json!(1)),
            ("personal_email", json!("nobody")),
            ("photo", json!("not-an-id")),
            ("group_service_start_date", json!("2019/01/02")),
            ("severance_interim_date", json!("2019.01.02")),
            ("residence_status", json!("visa")),
            ("work_arrangement", json!("NIGHTS")),
            ("qualifications", json!({"name": "x"})),
            (
                "emergency_contacts",
                json!([{ "name": "이", "relation": "FRIEND", "phone": "010", "contact_notified": true }]),
            ),
            (
                "emergency_contacts",
                json!([{ "name": "이", "relation": "OTHER", "phone": "abc", "contact_notified": true }]),
            ),
        ] {
            assert!(normalize(field, &value).is_err(), "{field} {value}");
        }
    }
}
