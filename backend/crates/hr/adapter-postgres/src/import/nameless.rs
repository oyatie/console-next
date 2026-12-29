// SPDX-License-Identifier: LicenseRef-Proprietary
//! The rows of a file that name nobody: never planned, so the check, the result and the file of
//! rows left out take them from what the parse noted.

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use console_hr_domain::import::normalize::employee_number;

use crate::HrError;
use crate::import::types::SkippedImportRow;

/// The run's rows without a name, as every other row left out is told: its place, its employee
/// number and why.
pub(crate) async fn nameless_rows(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    run_id: Uuid,
) -> Result<Vec<SkippedImportRow>, HrError> {
    let rows: Vec<(String, i32, String, Option<String>)> = sqlx::query_as(
        "SELECT r.source_sheet, r.source_row, r.source_key, \
                (SELECT r.raw_row ->> (c ->> 'normalized_header') \
                   FROM jsonb_array_elements(run.mapping_profile -> 'columns') c \
                  WHERE c ->> 'target' = 'employee_number' \
                    AND r.raw_row ->> (c ->> 'normalized_header') <> '' LIMIT 1) \
           FROM data_import_runs run \
          CROSS JOIN LATERAL jsonb_array_elements(run.mapping_profile -> 'notes') n \
           JOIN data_import_rows r ON r.org_id = run.org_id AND r.run_id = run.id \
            AND r.source_sheet = n ->> 'sheet' AND r.source_row = (n ->> 'row')::INTEGER \
          WHERE run.org_id = $1 AND run.id = $2 AND n ->> 'reason' = 'name_missing' \
          ORDER BY r.source_sheet, r.source_row",
    )
    .bind(org)
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows
        .into_iter()
        .map(|(sheet, row, source_key, number)| SkippedImportRow {
            sheet,
            row,
            source_key,
            employee_number: number.as_deref().and_then(employee_number),
            outcome: "refused".into(),
            reason_code: Some("name_missing".into()),
        })
        .collect())
}
