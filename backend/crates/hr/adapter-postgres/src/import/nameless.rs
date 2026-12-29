// SPDX-License-Identifier: LicenseRef-Proprietary
//! The rows of a file that name nobody: never planned, so the check, the result and the file of
//! rows left out take them from what the parse noted.

use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use console_hr_domain::import::normalize::employee_number;

use crate::HrError;
use crate::import::run_record::EmployeeImportRun;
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

/// The import list counts these rows too: the stored result does, while the summary the apply
/// command wrote knows only the planned ones.
pub(super) async fn count_as_told(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    runs: &mut [EmployeeImportRun],
) -> Result<(), HrError> {
    let ids: Vec<Uuid> = runs.iter().map(|run| run.id).collect();
    let told: Vec<(Uuid, Value, Value)> = sqlx::query_as(
        "SELECT id, apply_job #> '{report,input_rows}', apply_job #> '{report,skipped}' \
           FROM data_import_runs WHERE org_id = $1 AND id = ANY($2) \
            AND apply_job #> '{report,input_rows}' IS NOT NULL AND apply_job #> '{report,skipped}' IS NOT NULL",
    )
    .bind(org)
    .bind(&ids)
    .fetch_all(tx.as_mut())
    .await?;
    for (id, input_rows, skipped) in told {
        let run = runs.iter_mut().find(|run| run.id == id);
        if let Some(Value::Object(summary)) = run.and_then(|run| run.apply_summary.as_mut()) {
            summary.insert("input_rows".into(), input_rows);
            summary.insert("skipped".into(), skipped);
        }
    }
    Ok(())
}
