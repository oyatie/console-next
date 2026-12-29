// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a person on file takes of the facts staged apart (home address, personal email, note,
//! emergency contact, mobile phone). One that the record says already is nothing to do. A note and
//! a phone that differ are written. An address, an email or an emergency contact is written only
//! while the record has none: one that differs is a change left out, named by its field alone, since
//! the uploader does not read the recorded value here. A person is in a run once, so a trial run
//! says no more about their values than about the birth date it is matched on. A new person takes
//! every staged fact.

use std::collections::{BTreeMap, HashMap};

use console_hr_domain::import::facts::STAGED_FACTS;
use console_hr_domain::import::plan::{Deferred, FactChange, PlannedRow};
use console_hr_domain::profile::mask::RevealField;
use serde_json::Value;
use sqlx::Postgres;
use sqlx::types::Json;
use uuid::Uuid;

use crate::HrError;

pub(crate) async fn weigh(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, run): (Uuid, Uuid),
    plan: &mut [PlannedRow],
    staged: &BTreeMap<String, BTreeMap<String, String>>,
) -> Result<(), HrError> {
    let phones = phones(tx, (org, run), plan).await?;
    for row in plan.iter_mut() {
        let same = (phones.get(&row.source_key)).is_some_and(|(to, on)| on.as_ref() == Some(to));
        if same {
            row.staged_facts.retain(|field| field != "phone");
            settle_outcome(row);
        }
    }
    let people: Vec<Uuid> = (plan.iter())
        .filter(|row| !row.staged_facts.is_empty())
        .filter_map(|row| row.employee_id)
        .collect();
    if people.is_empty() {
        return Ok(());
    }
    let on_file: HashMap<Uuid, OnRecord> = sqlx::query_as(
        "SELECT e.id, pf.personal_email, rf.register_note, \
                (SELECT ARRAY[a.road_addr_part1 || COALESCE(', ' || a.detail, '') || COALESCE(' ' || a.road_addr_part2, ''), \
                              a.road_addr_part1 || COALESCE(', ' || a.detail, '')] \
                   FROM employee_addresses a WHERE a.org_id = rf.org_id AND a.id = rf.address_id) AS address, \
                (SELECT jsonb_agg(jsonb_build_object('name', c.name, 'relation', c.relation, 'phone', c.phone_e164)) \
                   FROM employee_emergency_contacts c WHERE c.org_id = e.org_id \
                    AND c.employee_id = e.id AND c.voided_at IS NULL) AS contacts \
         FROM employees e \
         LEFT JOIN employee_personal_facts pf ON pf.org_id = e.org_id AND pf.employee_id = e.id \
         LEFT JOIN employee_register_facts rf ON rf.org_id = e.org_id AND rf.employee_id = e.id \
         WHERE e.org_id = $1 AND e.id = ANY($2)",
    )
    .bind(org)
    .bind(&people)
    .fetch_all(tx.as_mut())
    .await?
    .into_iter()
    .map(|on: OnRecord| (on.id, on))
    .collect();
    for row in plan.iter_mut() {
        let (Some(id), Some(values)) = (row.employee_id, staged.get(&row.source_key)) else {
            continue;
        };
        let Some(on_record) = on_file.get(&id) else {
            continue;
        };
        row.staged_facts.retain(|named| {
            // The phone and the registration number are weighed on their own.
            let Some(field) = STAGED_FACTS.into_iter().find(|fact| fact == named) else {
                return true;
            };
            match values.get(field).and_then(|to| on_record.says(field, to)) {
                None => true,
                Some(true) => false,
                Some(false) if field == "register_note" => true,
                Some(false) => {
                    row.deferred.push(Deferred {
                        field,
                        from: None,
                        to: None,
                        route: "correction",
                    });
                    false
                }
            }
        });
        settle_outcome(row);
    }
    Ok(())
}

/// What the record holds of the facts staged apart, read to compare them: no value leaves here.
#[derive(sqlx::FromRow)]
struct OnRecord {
    id: Uuid,
    personal_email: Option<String>,
    register_note: Option<String>,
    /// On one line as the staff list writes it, and without the reference that ends it.
    address: Option<Vec<String>>,
    contacts: Option<Json<Vec<Contact>>>,
}

#[derive(serde::Deserialize)]
struct Contact {
    name: String,
    relation: String,
    phone: String,
}

impl OnRecord {
    /// Whether the record says `to` already; `None` when it has nothing there.
    fn says(&self, field: &str, to: &str) -> Option<bool> {
        match field {
            "personal_email" => {
                (self.personal_email.as_ref()).map(|on| on.eq_ignore_ascii_case(to))
            }
            "register_note" => (self.register_note.as_ref()).map(|on| on == to),
            "address" => self.address.as_ref().map(|lines| {
                let to = serde_json::from_str::<Value>(to).unwrap_or_default();
                let to = words(to["road_addr_part1"].as_str().unwrap_or_default());
                lines.iter().any(|line| words(line) == to)
            }),
            // Among those on record; a relation the file does not name reads as OTHER.
            "emergency_contacts" => self.contacts.as_ref().map(|on| {
                serde_json::from_str::<Vec<Contact>>(to).is_ok_and(|named| {
                    named.iter().all(|to| {
                        on.iter().any(|on| {
                            (&on.name, &on.phone) == (&to.name, &to.phone)
                                && (to.relation == "OTHER" || on.relation == to.relation)
                        })
                    })
                })
            }),
            _ => None,
        }
    }
}

/// An address's words, however its parts are set apart.
fn words(line: &str) -> Vec<String> {
    line.split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// An update that has nothing left to write is no change.
fn settle_outcome(row: &mut PlannedRow) {
    if row.outcome == "update"
        && row.diff.is_empty()
        && row.facts.is_empty()
        && row.staged_facts.is_empty()
    {
        row.outcome = "unchanged";
    }
}

/// The staged and the recorded phone of each row that names one, by `source_key`.
async fn phones(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, run): (Uuid, Uuid),
    rows: &[PlannedRow],
) -> Result<HashMap<String, (String, Option<String>)>, HrError> {
    let (keys, people): (Vec<&str>, Vec<Uuid>) = (rows.iter())
        .filter(|r| r.staged_facts.iter().any(|field| field == "phone"))
        .filter_map(|r| Some((r.source_key.as_str(), r.employee_id?)))
        .unzip();
    if keys.is_empty() {
        return Ok(HashMap::new());
    }
    let found: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT s.source_key, s.phone_e164, \
                CASE WHEN f.facts ? 'phone' THEN f.facts->>'phone' ELSE p.phone_e164 END \
         FROM unnest($3::TEXT[], $4::UUID[]) AS k(source_key, employee_id) \
         JOIN data_import_row_phones s ON s.org_id = $1 AND s.run_id = $2 AND s.source_key = k.source_key \
         CROSS JOIN LATERAL (SELECT console_employee_facts($1, k.employee_id) AS facts) f \
         LEFT JOIN employee_employment_profiles p ON p.org_id = $1 AND p.employee_id = k.employee_id",
    )
    .bind(org)
    .bind(run)
    .bind(&keys)
    .bind(&people)
    .fetch_all(tx.as_mut())
    .await?;
    Ok((found.into_iter())
        .map(|(key, to, on_file)| (key, (to, on_file)))
        .collect())
}

/// The phone each row changes, its recorded and new number as their masks, added to the row's
/// facts in the dry-run answer alone, as [`show_notes`] does.
pub(crate) async fn show_phones(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, run): (Uuid, Uuid),
    rows: &mut [PlannedRow],
) -> Result<(), HrError> {
    let phones = phones(tx, (org, run), rows).await?;
    let mask = |number: &String| RevealField::Phone.masked(number);
    for row in rows.iter_mut() {
        if row.staged_facts.iter().any(|field| field == "phone")
            && let Some((to, on_file)) = phones.get(&row.source_key)
        {
            row.facts.push(FactChange {
                field: "phone".into(),
                from: on_file.as_ref().map(mask),
                to: mask(to),
            });
        }
    }
    Ok(())
}

/// The note each row changes, its current and new text, added to the row's facts for a
/// caller who reads the note unmasked. Served in the dry-run answer alone: the summary is
/// stored before this runs, and the command record keeps no copy.
pub(crate) async fn show_notes(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
    rows: &mut [PlannedRow],
) -> Result<(), HrError> {
    let changes = |row: &PlannedRow| row.staged_facts.iter().any(|f| f == "register_note");
    let keys: Vec<&str> = (rows.iter())
        .filter(|r| changes(r))
        .map(|r| r.source_key.as_str())
        .collect();
    if keys.is_empty() {
        return Ok(());
    }
    let new: HashMap<String, String> = sqlx::query_as(
        "SELECT source_key, value FROM data_import_row_facts \
         WHERE org_id = $1 AND run_id = $2 AND field = 'register_note' AND source_key = ANY($3)",
    )
    .bind(org)
    .bind(run)
    .bind(&keys)
    .fetch_all(tx.as_mut())
    .await?
    .into_iter()
    .collect();
    let people: Vec<Uuid> = (rows.iter())
        .filter(|r| changes(r))
        .filter_map(|r| r.employee_id)
        .collect();
    let current: HashMap<Uuid, Option<String>> = sqlx::query_as(
        "SELECT employee_id, register_note FROM employee_register_facts \
         WHERE org_id = $1 AND employee_id = ANY($2)",
    )
    .bind(org)
    .bind(&people)
    .fetch_all(tx.as_mut())
    .await?
    .into_iter()
    .collect();
    for row in rows.iter_mut().filter(|r| changes(r)) {
        if let Some(to) = new.get(&row.source_key) {
            let from = row
                .employee_id
                .and_then(|id| current.get(&id).cloned().flatten());
            row.facts.push(FactChange {
                field: "register_note".into(),
                from,
                to: to.clone(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "plan_staged_tests.rs"]
mod tests;
