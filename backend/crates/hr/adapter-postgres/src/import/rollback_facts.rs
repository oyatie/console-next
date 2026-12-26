// SPDX-License-Identifier: LicenseRef-Proprietary
//! A run's facts in its rollback: what each one goes back to, from the run's own
//! ledger rows (the plan shows a governed value only as its mask), and whether a later
//! change holds the rollback after go-live.

use console_hr_domain::import::rollback::{Blocker, BlockerKind, InverseField};
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::HrError;
use crate::corrections::LockedEmployee;

/// The inverse fields of the facts `recorded` for one person, and the blockers of facts
/// changed since (only after go-live: `setup` takes later edits back with the run). An import
/// writes no date on a confirmed probation, so a confirmation is a later change too.
pub(crate) async fn inverse(
    tx: &mut Transaction<'_, Postgres>,
    (org, run, id, number): (Uuid, Uuid, Uuid, Option<&str>),
    head: &mut LockedEmployee,
    recorded: &[&Value],
    (setup, since): (bool, &str),
) -> Result<(Vec<InverseField>, Vec<Blocker>), HrError> {
    let wrote: Vec<(String, Option<Value>, Value)> = sqlx::query_as(
        "SELECT field, old_value, new_value FROM employee_corrections \
         WHERE org_id = $1 AND import_run_id = $2 AND employee_id = $3 \
           AND reason_code = 'IMPORT_APPLY'",
    )
    .bind(org)
    .bind(run)
    .bind(id)
    .fetch_all(tx.as_mut())
    .await?;
    let (mut fields, mut blockers) = (Vec::new(), Vec::new());
    for change in recorded {
        // A planned fact (`{field, from, to}`) or a staged fact the plan named.
        let Some(field) = change["field"].as_str().or_else(|| change.as_str()) else {
            continue;
        };
        let Some((_, old, new)) = wrote.iter().find(|(f, _, _)| f == field) else {
            continue;
        };
        let current = fact_text(field, head.current(field));
        let confirmed = (head.profile.as_mut())
            .filter(|_| field == "probation_end_date")
            .is_some_and(|profile| std::mem::take(&mut profile.probation_confirmed));
        if !setup && (confirmed || current != fact_value(field, Some(new))) {
            blockers.push(Blocker {
                employee_id: id,
                employee_number: number.map(str::to_owned),
                employee_name: None,
                kind: BlockerKind::ChangedSince,
                field: Some(field.into()),
                record: format!("/people/{id}"),
                since: since.into(),
            });
        }
        fields.push(InverseField {
            field: field.into(),
            current,
            before: fact_value(field, old.as_ref()),
        });
    }
    Ok((fields, blockers))
}

/// A stored fact as compared: a list or an address as canonical JSON, whatever spelled it.
fn fact_text(field: &str, stored: Option<&str>) -> Option<String> {
    let stored = stored?;
    match field {
        "address" => crate::import::fact_catalogs::canonical_address(stored),
        "qualifications" | "emergency_contacts" => serde_json::from_str::<Value>(stored)
            .ok()
            .map(|v| v.to_string()),
        _ => Some(stored.to_owned()),
    }
}

/// A ledger value as the same stored text.
fn fact_value(field: &str, value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => fact_text(field, Some(&other.to_string())),
    }
}
