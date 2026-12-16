// SPDX-License-Identifier: LicenseRef-Proprietary
//! The reference catalogs a run's roster fact cells are read against.

use console_hr_domain::import::facts::{FactCatalogs, country_keys};
use sqlx::Postgres;

use crate::HrError;

/// The reference catalogs roster fact cells are read against: the countries and
/// the residence statuses in force today.
pub async fn fact_catalogs(
    tx: &mut sqlx::Transaction<'_, Postgres>,
) -> Result<FactCatalogs, HrError> {
    let countries: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT code, label_ko, label_en, search_terms FROM country_code_versions \
         WHERE valid_from <= CURRENT_DATE AND (valid_to IS NULL OR CURRENT_DATE < valid_to)",
    )
    .fetch_all(tx.as_mut())
    .await?;
    let residence: Vec<String> = sqlx::query_scalar(
        "SELECT code FROM residence_status_versions \
         WHERE valid_from <= CURRENT_DATE AND (valid_to IS NULL OR CURRENT_DATE < valid_to)",
    )
    .fetch_all(tx.as_mut())
    .await?;
    Ok(FactCatalogs {
        countries: (countries.iter())
            .flat_map(|(code, ko, en, terms)| country_keys(code, ko, en, terms))
            .collect(),
        residence: residence.into_iter().collect(),
    })
}

/// A stored address as the plan compares it: its JSON with keys sorted and empty fields
/// left out, the same however the row or the check spelled it.
#[must_use]
pub fn canonical_address(json: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let fields: std::collections::BTreeMap<&String, &serde_json::Value> =
        (value.as_object()?.iter())
            .filter(|(_, v)| !v.is_null())
            .collect();
    serde_json::to_string(&fields).ok()
}

/// A run row's facts finished where the record's own checks live: a one-line address goes
/// through the register's address check, and one it refuses is held.
pub fn finish_facts(
    facts: &mut std::collections::BTreeMap<String, String>,
    unread: &mut Vec<String>,
) {
    let Some(input) = facts.remove("address") else {
        return;
    };
    match crate::register_facts::normalize("address", &serde_json::Value::String(input)) {
        Ok(Some(checked)) => {
            if let Some(address) = canonical_address(&checked) {
                facts.insert("address".to_owned(), address);
            }
        }
        _ => {
            unread.push("address".to_owned());
            unread.sort();
        }
    }
}

/// A person's recorded facts in the stored form the correction path writes: a date as its
/// day, a list as compact JSON, an address as [`canonical_address`] reads it.
#[must_use]
pub fn stored_facts(
    recorded: Option<std::collections::BTreeMap<String, serde_json::Value>>,
) -> std::collections::BTreeMap<String, String> {
    (recorded.unwrap_or_default().into_iter())
        .map(|(field, value)| match value {
            serde_json::Value::String(text) => (field, text),
            address @ serde_json::Value::Object(_) => (
                field,
                canonical_address(&address.to_string()).unwrap_or_default(),
            ),
            other => (field, other.to_string()),
        })
        .collect()
}
