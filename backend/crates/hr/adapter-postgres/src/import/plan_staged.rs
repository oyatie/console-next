// SPDX-License-Identifier: LicenseRef-Proprietary
//! A person on file takes a staged fact (home address, personal email, note, emergency
//! contact) at the uploader's read level, so the plan neither confirms a guess nor overwrites
//! blind. The note is served unmasked to the org-wide directory manager every import requires:
//! compared, an equal one is not planned. An address, email or emergency contact the record
//! already holds is kept and named in the review, never compared; an empty one is set from the
//! file. A mobile phone is written when it differs: a person is in a run once, so a trial run
//! says no more about their number than about the birth date it is matched on. A new person
//! takes every staged fact.

use std::collections::{BTreeMap, HashMap};

use console_hr_domain::import::plan::{FactChange, PlannedRow};
use console_hr_domain::profile::mask::RevealField;
use sqlx::Postgres;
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
            row.staged_kept.retain(|field| field != "phone");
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
    let on_file: HashMap<Uuid, (bool, bool, bool, Option<String>)> = sqlx::query_as(
        "SELECT e.id, pf.personal_email IS NOT NULL, rf.address_id IS NOT NULL, \
                EXISTS (SELECT 1 FROM employee_emergency_contacts c WHERE c.org_id = e.org_id \
                          AND c.employee_id = e.id AND c.voided_at IS NULL), rf.register_note \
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
    .map(|(id, email, address, contact, note)| (id, (email, address, contact, note)))
    .collect();
    for row in plan.iter_mut() {
        let (Some(id), Some(values)) = (row.employee_id, staged.get(&row.source_key)) else {
            continue;
        };
        let Some((email, address, contact, note)) = on_file.get(&id) else {
            continue;
        };
        let mut kept = Vec::new();
        row.staged_facts.retain(|field| {
            let holds = match field.as_str() {
                "address" => *address,
                "personal_email" => *email,
                "emergency_contacts" => *contact,
                // The note the uploader reads: planned only when it differs.
                "register_note" => return note.as_ref() != values.get(field),
                _ => false,
            };
            if holds {
                kept.push(field.clone());
            }
            !holds
        });
        row.staged_kept.extend(kept);
        settle_outcome(row);
    }
    Ok(())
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
        .filter(|r| (r.staged_facts.iter().chain(&r.staged_kept)).any(|field| field == "phone"))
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
