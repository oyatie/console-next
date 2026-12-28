// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a download's record says of the file: its name and whom the list was narrowed to.

use console_platform_authz::Principal;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Transaction};

use crate::HrError;
use crate::directory::read_filters::EmployeeListQuery;

pub(super) fn is_file_name(name: &str) -> bool {
    (1..=200).contains(&name.len()) && !name.contains(|c: char| c.is_control() || "/\\".contains(c))
}

/// The list's filter for the download's record: places by name, picked people by their number,
/// and of a search only that there was one, since it is mostly a person's name.
pub(super) async fn filter_words(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    query: &EmployeeListQuery,
    excluded: usize,
) -> Result<Value, HrError> {
    let mut words = Map::new();
    let given = serde_json::to_value(query).map_err(|e| HrError::internal(e.to_string()))?;
    for (key, value) in given.as_object().into_iter().flatten() {
        let place = match key.as_str() {
            "limit" | "offset" | "sort" | "cursor" | "as_of" => continue,
            "with_roster_stamp" | "with_departments" => continue,
            _ if value.is_null() || value == "" => continue,
            "legal_entity_id" => Some("LEGAL_ENTITY"),
            "workplace_id" => Some("WORKPLACE"),
            "org_unit_id" => Some("DEPARTMENT"),
            _ => None,
        };
        let word = match (place, key.as_str()) {
            (Some(kind), _) => {
                let name: Option<String> =
                    sqlx::query_scalar("SELECT access_review_scope_name($1, $2, $3::uuid, now())")
                        .bind(*principal.org_id.as_uuid())
                        .bind(kind)
                        .bind(value.as_str())
                        .fetch_one(tx.as_mut())
                        .await?;
                json!(name)
            }
            (None, "ids" | "employee_number") => {
                json!(value.as_str().map_or(0, |list| list.split(',').count()))
            }
            (None, "search") => json!(true),
            (None, _) => value.clone(),
        };
        words.insert(key.clone(), word);
    }
    if excluded > 0 {
        words.insert("excluded".into(), json!(excluded));
    }
    Ok(Value::Object(words))
}
