// SPDX-License-Identifier: LicenseRef-Proprietary
//! Holds the attendance rows whose employee number and name are not one person's.
use std::collections::BTreeSet;

use console_hr_adapter_postgres::HrError;
use console_hr_adapter_postgres::import::parsed::ImportRowStatus;
use console_kernel_core::named_row::{Named, mismatch};
use sqlx::Postgres;
use uuid::Uuid;

use super::attendance_import_batch::load_employees_by_number;
use super::{AttendanceEmployeeResolution, ParsedAttendanceImportRow};

/// Why a row that says this name is not about the person its number found.
pub(super) fn other_person(
    name: Option<&str>,
    found: &AttendanceEmployeeResolution,
) -> Option<(&'static str, &'static str)> {
    let row = Named { number: None, name };
    let on_file = Named {
        number: found.employee_number.as_deref(),
        name: Some(&found.name),
    };
    mismatch(row, on_file)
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
    for row in rows {
        let found = row.employee_number.as_ref().and_then(|n| by_number.get(n));
        let Some([person]) = found.map(Vec::as_slice) else {
            continue;
        };
        if let Some((code, _)) = other_person(row.employee_name.as_deref(), person) {
            row.row_status = ImportRowStatus::Error;
            row.validation_errors.push(code.to_owned());
        }
    }
    Ok(())
}
