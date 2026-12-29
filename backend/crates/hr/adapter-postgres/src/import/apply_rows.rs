//! BW-10 the rows the leave command applies, built from a checked plan:
//! `insert` with every value of the new person (the employee number the plan
//! previewed, or none: "no employee number assigned"), `update` with only the
//! fields import may write. Unchanged and excluded rows are not sent.

use std::collections::BTreeMap;

use console_hr_domain::import::plan::{NewPerson, PLACE_FIELDS, PlannedRow};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::import::company::company_of;
use crate::import::types::StoredEmployeeImportRow;

/// The migration mark of a former employee and the unit name that bound no
/// unit ("unplaced · source department", kept on the person: MR-7).
fn metadata(person: &NewPerson, source: &StoredEmployeeImportRow) -> Value {
    let mut metadata = Map::new();
    if person.migrated_former {
        metadata.insert("migrated_former_employee".into(), json!(true));
    }
    // Each data-health flag is kept with the person's import record.
    for flag in &person.data_health_flags {
        metadata.insert((*flag).into(), json!(true));
    }
    if let Some(name) = &person.unresolved_org_unit {
        metadata.insert("unresolved_org_unit".into(), json!(name));
    }
    if person.workplace_id.is_none()
        && person.status != "EXITED"
        && let Some(name) = &source.canonical.workplace
    {
        metadata.insert("unresolved_workplace".into(), json!(name));
    }
    Value::Object(metadata)
}

/// A line that only brings a registration number changes nothing else of the person: it goes in whatever else was saved on
/// the record since the plan, which therefore does not say when it saw them.
pub fn number_alone(row: &PlannedRow) -> bool {
    row.outcome == "update"
        && row.diff.is_empty()
        && row.facts.is_empty()
        && row.first_place.is_none()
        && row.staged_facts == ["rrn"]
}

/// The batch compares each person with when they were last changed: for those lines as they stand once the import has
/// their row.
pub async fn as_they_stand(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    plan: &mut [PlannedRow],
) -> Result<(), sqlx::Error> {
    let people: Vec<Uuid> = (plan.iter().filter(|row| number_alone(row)))
        .filter_map(|row| row.employee_id)
        .collect();
    if people.is_empty() {
        return Ok(());
    }
    let now: BTreeMap<Uuid, String> = sqlx::query_as(
        "SELECT id, to_jsonb(updated_at) #>> '{}' FROM employees WHERE org_id = $1 AND id = ANY($2) \
         ORDER BY id FOR NO KEY UPDATE",
    )
    .bind(org)
    .bind(people)
    .fetch_all(tx.as_mut())
    .await?
    .into_iter()
    .collect();
    for row in plan.iter_mut().filter(|row| number_alone(row)) {
        row.observed = row.employee_id.and_then(|person| now.get(&person).cloned());
    }
    Ok(())
}

/// The p_rows of `leave_api.apply_employee_import_batch` v2. Every employee
/// number is the one the dry run showed (IMPORT-2: assigned in the plan, never
/// here); a person recorded on leave of absence is inserted current and the
/// settle records the leave of absence from its start date (decisions #26).
/// `entities` names the legal entity of each workplace the plan places someone
/// at (`company::entity_names`): a new person's legal entity text (r3:hire-01).
pub fn batch_rows(
    stored: &[StoredEmployeeImportRow],
    plan: &[PlannedRow],
    entities: &BTreeMap<Uuid, String>,
) -> Value {
    let mut items = Vec::new();
    for (source, row) in stored.iter().zip(plan) {
        match (row.outcome, &row.new_person, row.employee_id) {
            ("insert", Some(person), _) => {
                items.push(json!({
                    "action": "insert",
                    "source_key": row.source_key,
                    "employee_number": person.employee_number,
                    "name": row.name,
                    "company": company_of(person.workplace_id, entities),
                    "status": if person.status == "ON_LEAVE" { "ACTIVE" } else { person.status },
                    "hire_date": person.hire_date,
                    "exit_date": person.exit_date,
                    "birth_date": person.birth_date,
                    "id_type": person.id_type,
                    "org_unit": person.org_unit,
                    "org_unit_id": person.org_unit_id,
                    "job": source.canonical.job,
                    "position": source.canonical.position,
                    "worksite_name": source.canonical.worksite_name,
                    "worksite_address": source.canonical.worksite_address,
                    "metadata": metadata(person, source),
                }));
            }
            ("update", _, Some(employee_id)) => {
                // Employment type lives on the employment profile and a first place is an
                // assignment: the settle step writes them (MR-7), the batch only the
                // employee columns.
                let set: Map<String, Value> = row
                    .diff
                    .iter()
                    .filter(|change| {
                        change.field != "employment_type" && !PLACE_FIELDS.contains(&change.field)
                    })
                    .map(|change| (change.field.to_owned(), json!(change.to)))
                    .collect();
                items.push(json!({
                    "action": "update",
                    "source_key": row.source_key,
                    "name": row.name,
                    "employee_id": employee_id,
                    "employee_number": row.employee_number,
                    "expected_updated_at": row.observed,
                    "set": set,
                }));
            }
            _ => {}
        }
    }
    Value::Array(items)
}
