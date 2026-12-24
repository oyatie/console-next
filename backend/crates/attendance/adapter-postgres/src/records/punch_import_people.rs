// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which person a punch row means: found by id or number, checked against every detail it gives.

use std::collections::{HashMap, HashSet};

use console_attendance_application::punch_import::ParsedPunchRow;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::schedule::ScheduleStoreError;

pub(super) struct Person {
    pub number: Option<String>,
    pub name_key: String,
}

/// The people a file may mean.
#[derive(Default)]
pub(super) struct People {
    /// Who holds each number; nobody when several do.
    pub by_number: HashMap<String, Option<Uuid>>,
    pub by_id: HashMap<Uuid, Person>,
    /// The file's names, spelled for comparison.
    pub name_keys: HashMap<String, String>,
}

pub(super) async fn load_people(
    tx: &mut Transaction<'_, Postgres>,
    rows: &[ParsedPunchRow],
) -> Result<People, ScheduleStoreError> {
    let numbers: Vec<String> = rows
        .iter()
        .filter_map(|r| r.employee_number.as_ref().map(|s| s.trim().to_owned()))
        .filter(|s| !s.is_empty())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let explicit_ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|r| r.employee_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    // Names compare as the roster import compares them: the file's composed, spaces and case aside,
    // by the database.
    let names: Vec<&str> = rows
        .iter()
        .filter_map(|r| r.employee_name.as_deref())
        .collect();
    let mut people = People {
        name_keys: sqlx::query_as::<_, (String, String)>(
            r"SELECT DISTINCT name, lower(regexp_replace(normalize(name, NFC), '\s', '', 'g')) FROM unnest($1::text[]) AS n(name)",
        )
        .bind(&names)
        .fetch_all(tx.as_mut())
        .await?
        .into_iter()
        .collect(),
        ..People::default()
    };
    let found: Vec<(Uuid, Option<String>, String)> = sqlx::query_as(
        r"SELECT id, employee_number, lower(regexp_replace(name, '\s', '', 'g')) FROM person_employees_current
          WHERE voided_at IS NULL AND (id = ANY($1) OR employee_number = ANY($2))",
    )
    .bind(&explicit_ids)
    .bind(&numbers)
    .fetch_all(tx.as_mut())
    .await?;
    for (id, number, name_key) in found {
        if let Some(number) = number.clone() {
            people
                .by_number
                .entry(number)
                .and_modify(|slot| *slot = None)
                .or_insert(Some(id));
        }
        people.by_id.insert(id, Person { number, name_key });
    }
    Ok(people)
}

pub(super) type Reason = (&'static str, &'static str);

/// The one person a row means. A row whose details belong to different people names the one its
/// id or number found, beside the reason it is held.
pub(super) fn resolve_row(
    row: &ParsedPunchRow,
    people: &People,
) -> Result<(Uuid, Option<Reason>), Reason> {
    let number = row.employee_number.as_deref().map(str::trim);
    let number = number.filter(|s| !s.is_empty());
    let id = match (row.employee_id, number) {
        (Some(id), _) => id,
        (None, Some(number)) => match people.by_number.get(number) {
            Some(Some(id)) => *id,
            Some(None) => {
                return Err((
                    "employee_ambiguous",
                    "employee_number matches multiple employees",
                ));
            }
            None => return Err(("employee_not_found", "employee_number was not found")),
        },
        (None, None) => {
            return Err((
                "employee_missing",
                "row must include employee_id or employee_number",
            ));
        }
    };
    let person = people.by_id.get(&id).ok_or((
        "employee_not_found",
        "employee_id does not match an active employee",
    ))?;
    let name = row.employee_name.as_ref();
    let held = if number.is_some() && number != person.number.as_deref() {
        Some((
            "employee_number_mismatch",
            "employee_number is not this employee's",
        ))
    } else if name.is_some_and(|name| people.name_keys.get(name) != Some(&person.name_key)) {
        Some((
            "employee_name_mismatch",
            "employee_name is not this employee's",
        ))
    } else {
        None
    };
    Ok((id, held))
}
