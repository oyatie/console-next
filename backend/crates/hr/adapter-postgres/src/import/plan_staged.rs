// SPDX-License-Identifier: LicenseRef-Proprietary
//! A person on file takes a staged fact (home address, personal email, note) at the
//! uploader's read level, so the plan neither confirms a guess nor overwrites blind. The note
//! is served unmasked to the org-wide directory manager every import requires: compared, an
//! equal one is not planned. An address or email is served only by the governed reveal: one
//! the record already holds is kept and named in the review, never compared; an empty one is
//! set from the file. A new person takes every staged fact.

use std::collections::{BTreeMap, HashMap};

use console_hr_domain::import::plan::PlannedRow;
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;

pub(crate) async fn weigh(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    plan: &mut [PlannedRow],
    staged: &BTreeMap<String, BTreeMap<String, String>>,
) -> Result<(), HrError> {
    let people: Vec<Uuid> = (plan.iter())
        .filter(|row| !row.staged_facts.is_empty())
        .filter_map(|row| row.employee_id)
        .collect();
    if people.is_empty() {
        return Ok(());
    }
    let on_file: HashMap<Uuid, (bool, bool, Option<String>)> = sqlx::query_as(
        "SELECT e.id, pf.personal_email IS NOT NULL, rf.address_id IS NOT NULL, rf.register_note \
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
    .map(|(id, email, address, note)| (id, (email, address, note)))
    .collect();
    for row in plan.iter_mut() {
        let (Some(id), Some(values)) = (row.employee_id, staged.get(&row.source_key)) else {
            continue;
        };
        let Some((email, address, note)) = on_file.get(&id) else {
            continue;
        };
        let mut kept = Vec::new();
        row.staged_facts.retain(|field| {
            let holds = match field.as_str() {
                "address" => *address,
                "personal_email" => *email,
                // The note the uploader reads: planned only when it differs.
                _ => return note.as_ref() != values.get(field),
            };
            if holds {
                kept.push(field.clone());
            }
            !holds
        });
        row.staged_kept = kept;
        if row.outcome == "update"
            && row.diff.is_empty()
            && row.facts.is_empty()
            && row.staged_facts.is_empty()
        {
            row.outcome = "unchanged";
        }
    }
    Ok(())
}
