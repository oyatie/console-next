// SPDX-License-Identifier: LicenseRef-Proprietary
//! The rows of a file that name nobody: never planned, so the check, the result and the file of
//! rows left out take them from what the parse noted.

use std::collections::HashSet;

use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use console_hr_domain::import::normalize::employee_number;

use crate::HrError;
use crate::import::canonical::json_value_text;
use crate::import::preview::notes_from;
use crate::import::run_record::EmployeeImportRun;
use crate::import::types::SkippedImportRow;

const PROFILE: &str = "SELECT mapping_profile FROM data_import_runs WHERE org_id = $1 AND id = $2";

/// Without the notes: a statement that unpacks them beside the rows reads all of them again for each row.
const ROWS: &str = "SELECT source_sheet, source_row, source_key, raw_row FROM data_import_rows \
      WHERE org_id = $1 AND run_id = $2 AND row_status = 'PRESERVED' ORDER BY source_sheet, source_row";

/// The run's rows without a name, as every other row left out is told: its place, its employee
/// number and why.
pub(crate) async fn nameless_rows(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    run_id: Uuid,
) -> Result<Vec<SkippedImportRow>, HrError> {
    let profile: Value = sqlx::query_scalar(PROFILE)
        .bind(org)
        .bind(run_id)
        .fetch_one(tx.as_mut())
        .await?;
    let noted: HashSet<(String, i32)> = (notes_from(&profile).into_iter())
        .filter(|note| note.reason == "name_missing")
        .filter_map(|note| Some((note.sheet, note.row?)))
        .collect();
    if noted.is_empty() {
        return Ok(Vec::new());
    }
    let headers: Vec<&str> = (profile["columns"].as_array().into_iter().flatten())
        .filter(|column| column["target"] == "employee_number")
        .filter_map(|column| column["normalized_header"].as_str())
        .collect();
    let rows: Vec<(String, i32, String, Value)> = sqlx::query_as(ROWS)
        .bind(org)
        .bind(run_id)
        .fetch_all(tx.as_mut())
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(sheet, row, source_key, cells)| {
            let at = (sheet, row);
            noted.contains(&at).then(|| SkippedImportRow {
                sheet: at.0,
                row,
                source_key,
                employee_number: (headers.iter())
                    .find_map(|header| json_value_text(&cells[*header]))
                    .as_deref()
                    .and_then(employee_number),
                outcome: "refused".into(),
                reason_code: Some("name_missing".into()),
                refusal_field: None,
            })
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

#[cfg(test)]
#[path = "nameless_tests.rs"]
mod tests;
