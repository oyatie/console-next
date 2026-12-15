// SPDX-License-Identifier: LicenseRef-Proprietary
//! Before go-live a re-uploaded form corrects a person's name and hire date. The plan names them in
//! the row's diff; the leave batch never writes them: the settle applies them through the path the
//! person page uses in setup (`corrections::apply_fields_in_tx`), so the hire date follows to its
//! readers and each field gets its ledger row, tied to the run so the rollback restores it.

use serde_json::Value;
use uuid::Uuid;

use crate::HrError;
use crate::corrections::{
    FieldValue, LedgerMeta, apply_fields_in_tx, lock_employee, normalize_value,
};

/// The diff fields applied as corrections, never by the leave batch.
pub const FIELDS: [&str; 2] = ["name", "hire_date"];

/// Applies the corrections among `diff` (the stored plan row's) to `employee`; how many fields
/// changed. A field that already reads as the file's is left alone, so a resumed settle repeats
/// nothing.
pub async fn apply(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    (org, actor, run): (Uuid, Uuid, Uuid),
    employee: Uuid,
    diff: &[Value],
    reason_code: &str,
) -> Result<usize, HrError> {
    let wanted: Vec<(&str, &Value)> = (diff.iter())
        .filter_map(|change| Some((change["field"].as_str()?, &change["to"])))
        .filter(|(field, _)| FIELDS.contains(field))
        .collect();
    if wanted.is_empty() {
        return Ok(0);
    }
    let head = lock_employee(tx, org, employee).await?;
    let mut fields: Vec<FieldValue> = Vec::new();
    for (field, to) in wanted {
        let value = normalize_value(field, to)?;
        if head.current(field) != value.as_deref() {
            fields.push((field.to_owned(), value));
        }
    }
    if !fields.is_empty() {
        let meta = LedgerMeta {
            import_run_id: Some(run),
            reason_code,
            note: None,
            corrected_by: actor,
            change_request_id: None,
            review_required: false,
            batch_id: None,
        };
        apply_fields_in_tx(tx, org, employee, &head, &fields, &meta).await?;
    }
    Ok(fields.len())
}
