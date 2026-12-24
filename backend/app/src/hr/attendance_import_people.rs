// SPDX-License-Identifier: LicenseRef-Proprietary
//! Holds the attendance rows whose employee number and name are not one person's.
use std::collections::{BTreeSet, HashMap};

use console_hr_adapter_postgres::HrError;
use console_hr_adapter_postgres::import::parsed::ImportRowStatus;
use console_platform_db::named_row::{Mismatch, NamedRow, mismatches};
use sqlx::Postgres;
use uuid::Uuid;

use super::attendance_import_batch::load_employees_by_number;
use super::{AttendanceEmployeeResolution, ParsedAttendanceImportRow};

/// For each row's number and name, the person the number found when the name is somebody else's.
pub(super) async fn other_people<'a>(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    by_number: &HashMap<String, Vec<AttendanceEmployeeResolution>>,
    rows: impl Iterator<Item = (&'a Option<String>, &'a Option<String>)>,
) -> Result<Vec<Option<Mismatch>>, HrError> {
    let (mut held, mut found, mut named) = (Vec::new(), Vec::new(), Vec::new());
    for (number, name) in rows {
        if let Some([person]) = number
            .as_ref()
            .and_then(|n| by_number.get(n))
            .map(Vec::as_slice)
        {
            found.push(held.len());
            named.push(NamedRow {
                person: person.id,
                number: None,
                name: name.as_deref(),
            });
        }
        held.push(None);
    }
    for (row, other) in found
        .into_iter()
        .zip(mismatches(tx.as_mut(), &named).await?)
    {
        held[row] = other;
    }
    Ok(held)
}

/// Shows those rows as errors in the preview. The stored rows stay as the file has them: the dry
/// run and applying compare again, so a name corrected in the meantime counts.
pub(super) async fn hold_in_preview(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    rows: &mut [ParsedAttendanceImportRow],
) -> Result<(), HrError> {
    let numbers: BTreeSet<String> = rows
        .iter()
        .filter_map(|r| r.employee_number.clone())
        .collect();
    let by_number = load_employees_by_number(tx, org_uuid, numbers).await?;
    let said = rows.iter().map(|r| (&r.employee_number, &r.employee_name));
    let held = other_people(tx, &by_number, said).await?;
    for (row, other) in rows.iter_mut().zip(held) {
        if let Some(other) = other {
            row.row_status = ImportRowStatus::Error;
            row.validation_errors.push(other.code.to_owned());
        }
    }
    Ok(())
}
