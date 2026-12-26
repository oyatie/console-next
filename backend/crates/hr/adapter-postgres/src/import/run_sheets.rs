// SPDX-License-Identifier: LicenseRef-Proprietary
//! What became of each sheet of a run's file, from the reading stored with the run.

use serde_json::{Value, json};
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::import::period::without_period;
use crate::import::workbook::left_out;

pub async fn read(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
) -> Result<Option<Value>, HrError> {
    let (stored, period): (Option<Value>, bool) = sqlx::query_as(
        "SELECT mapping_profile->'sheets', pay_period_start IS NOT NULL \
           FROM data_import_runs WHERE org_id = $1 AND id = $2",
    )
    .bind(org)
    .bind(run)
    .fetch_one(tx.as_mut())
    .await?;
    Ok(stored.map(|stored| run_sheets(&stored, period)))
}

/// Each sheet with the columns left out of it, named as before the import: also the days and hours
/// of a run without a pay period.
pub fn run_sheets(stored: &Value, period: bool) -> Value {
    let sheet = |stored: &Value| {
        let mut sheet = json!({ "name": stored["name"], "status": stored["status"] });
        let left = if period {
            left_out(&stored["columns"])
        } else {
            left_out(&without_period(&stored["columns"]))
        };
        if !left.is_empty() {
            sheet["left_out"] = left.into();
        }
        sheet
    };
    (stored.as_array().into_iter().flatten())
        .map(sheet)
        .collect()
}
