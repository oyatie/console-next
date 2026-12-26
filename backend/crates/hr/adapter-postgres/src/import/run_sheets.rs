// SPDX-License-Identifier: LicenseRef-Proprietary
//! What became of each sheet of a run's file, from the reading stored with the run.

use serde_json::{Value, json};
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::import::workbook::left_out;

pub async fn read(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
) -> Result<Option<Value>, HrError> {
    let stored: Option<Value> = sqlx::query_scalar(
        "SELECT mapping_profile->'sheets' FROM data_import_runs WHERE org_id = $1 AND id = $2",
    )
    .bind(org)
    .bind(run)
    .fetch_one(tx.as_mut())
    .await?;
    Ok(stored.as_ref().map(run_sheets))
}

/// Each sheet with the columns left out of it, named as before the import.
pub fn run_sheets(stored: &Value) -> Value {
    let sheet = |stored: &Value| {
        let mut sheet = json!({ "name": stored["name"], "status": stored["status"] });
        let left = left_out(&stored["columns"]);
        if !left.is_empty() {
            sheet["left_out"] = left.into();
        }
        sheet
    };
    (stored.as_array().into_iter().flatten())
        .map(sheet)
        .collect()
}
