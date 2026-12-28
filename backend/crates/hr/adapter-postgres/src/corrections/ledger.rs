// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the correction ledger holds of a field, and the rows a change of a person's facts leaves on their
//! other records.

use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::head::LockedEmployee;
use crate::{HrError, personal_facts, register_facts};

/// The ledger's old value: NULL for a first recording; a register item's
/// address or career list as JSON.
pub(super) fn ledger_old(head: &LockedEmployee, field: &str) -> Option<serde_json::Value> {
    head.current(field)
        .map(|old| ledger_value(field, Some(old)))
}

/// A stored value as the ledger (and a bulk plan's comparison) sees it.
pub(crate) fn ledger_value(field: &str, value: Option<&str>) -> serde_json::Value {
    if register_facts::is_register_field(field) {
        register_facts::ledger_value(field, value)
    } else if personal_facts::is_personal_field(field) {
        personal_facts::ledger_value(field, value)
    } else {
        json!(value)
    }
}

/// A name, a birth date and a phone are the person's: the database writes them onto the person's other
/// employment records too. Each of those this transaction changed gets the ledger rows of `employees` as
/// well, so its history and the question about a lost race name who changed it.
pub(crate) async fn ledger_other_records(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employees: &[Uuid],
) -> Result<(), HrError> {
    sqlx::query(
        "INSERT INTO employee_corrections \
           (org_id, employee_id, field, old_value, new_value, reason_code, note, corrected_by) \
         SELECT c.org_id, e.id, c.field, c.old_value, c.new_value, c.reason_code, c.note, c.corrected_by \
         FROM employee_corrections c \
         JOIN employee_person_bindings own ON own.org_id = c.org_id AND own.employee_id = c.employee_id \
         JOIN employee_person_bindings other ON other.org_id = own.org_id \
           AND other.person_id = own.person_id AND other.employee_id <> own.employee_id \
         JOIN employees e ON e.org_id = other.org_id AND e.id = other.employee_id \
         WHERE c.org_id = $1 AND c.employee_id = ANY($2) AND c.created_at = now() AND e.updated_at = now() \
           AND c.field IN ('name', 'birth_date', 'phone') \
           AND NOT EXISTS (SELECT 1 FROM employee_corrections told WHERE told.org_id = e.org_id \
             AND told.employee_id = e.id AND told.field = c.field AND told.created_at = now())",
    )
    .bind(org)
    .bind(employees)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
