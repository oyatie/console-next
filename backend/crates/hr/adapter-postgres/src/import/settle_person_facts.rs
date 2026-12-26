// SPDX-License-Identifier: LicenseRef-Proprietary
//! The facts a planned row records on a person, and what each one is.

use std::collections::BTreeMap;

use console_hr_domain::import::facts::STAGED_FACTS;
use serde_json::{Value, json};
use sqlx::Postgres;
use uuid::Uuid;

use super::ledger;
use crate::HrError;
use crate::corrections::{PROFILE_FIELDS, read_employee, update_profile_in_tx};

/// The facts a planned row records (`facts`: `{field, from, to}`), each written to the
/// person's personal facts, register or profile with its ledger row, once per run: a value is
/// written only when its ledger row is new, so a replayed settle changes nothing a later
/// correction made.
pub(super) async fn record_facts(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, actor, run): (Uuid, Uuid, Uuid),
    employee: Uuid,
    facts: &[Recordable],
) -> Result<usize, HrError> {
    // The ledger's old value is the record's own, read here.
    let head = read_employee(tx, org, employee).await?;
    let mut ledgered = 0;
    let mut profile = Vec::new();
    for (field, to, staged) in facts {
        let (field, to) = (field.as_str(), to.as_deref());
        let old = head.current(field);
        // An address or email the uploader cannot read is never overwritten: one recorded
        // since the plan stays as it is.
        if *staged && !["register_note", "phone"].contains(&field) && old.is_some() {
            continue;
        }
        let change = json!({
            "field": field,
            "from": crate::corrections::ledger_value(field, old),
            "to": crate::corrections::ledger_value(field, to),
        });
        if !ledger(tx, org, actor, run, employee, &change).await? {
            continue;
        }
        ledgered += 1;
        let item = [(field, to)];
        if PROFILE_FIELDS.contains(&field) {
            profile.push(item[0]);
        } else if field == "emergency_contacts" {
            crate::personal_facts::store::write_imported_contacts(tx, org, employee, actor, to)
                .await?;
        } else if crate::register_facts::is_register_field(field) {
            crate::register_facts::store::write_in_tx(tx, org, employee, &item, actor, None)
                .await?;
        } else {
            crate::personal_facts::store::write_in_tx(tx, org, employee, &item, actor).await?;
        }
    }
    if !profile.is_empty() {
        let who = (org, actor, employee);
        update_profile_in_tx(tx, who, head.profile.is_some(), |name| {
            let (_, to) = profile.iter().find(|(field, _)| *field == name)?;
            Some(to.map(str::to_owned))
        })
        .await?;
    }
    Ok(ledgered)
}

/// A fact to record: its field, its stored form, and whether its value came from the stage.
pub(super) type Recordable = (String, Option<String>, bool);

/// A planned row's facts to record: the plan's own, and the staged ones it names with their
/// values from the stage (one already taken, or never staged, records nothing).
pub(super) fn recordable(
    row: &Value,
    source_key: &str,
    staged: &BTreeMap<(String, String), String>,
) -> Vec<Recordable> {
    let planned = (row["facts"].as_array().into_iter().flatten()).filter_map(|fact| {
        let field = fact["field"].as_str()?;
        (!STAGED_FACTS.contains(&field)).then(|| {
            (
                field.to_owned(),
                fact["to"].as_str().map(str::to_owned),
                false,
            )
        })
    });
    let named = row["staged_facts"].as_array().into_iter().flatten();
    let from_stage = named.filter_map(Value::as_str).filter_map(|field| {
        let value = staged.get(&(source_key.to_owned(), field.to_owned()))?;
        Some((field.to_owned(), Some(value.clone()), true))
    });
    planned.chain(from_stage).collect()
}
