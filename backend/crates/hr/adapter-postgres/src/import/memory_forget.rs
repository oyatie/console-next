// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a rolled-back run taught the mapping memory is forgotten with it.

use console_hr_domain::import::detect::memory_key;
use console_hr_domain::import::exit_day::exit_day_memory_key;
use console_hr_domain::import::plan::Decisions;
use console_hr_domain::import::roster_cells::{SHEET_CONFIRMED, sheet_memory_key};
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::import::memory::value_rows;

/// Forgets what a rolled-back run mapped, so its file is read afresh: each remembered sheet,
/// label and value that still holds the run's answer. An entry written again after the run
/// mapped it (a later file answered the same) is that file's answer and stays.
pub async fn forget_run(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
) -> Result<(), HrError> {
    let (sheets, decisions): (Option<serde_json::Value>, Option<serde_json::Value>) =
        sqlx::query_as(
            "SELECT mapping_profile->'sheets', dry_run_decisions FROM data_import_runs \
              WHERE org_id = $1 AND id = $2",
        )
        .bind(org)
        .bind(run)
        .fetch_one(tx.as_mut())
        .await?;
    let mut labels: Vec<(String, Option<String>)> = Vec::new();
    for sheet in sheets
        .iter()
        .flat_map(|s| s.as_array().into_iter().flatten())
    {
        if let Some(name) = sheet["name"].as_str() {
            let answer = if sheet["status"] == "skipped" {
                "skip"
            } else {
                "import"
            };
            labels.push((sheet_memory_key(name), Some(answer.into())));
            // A sheet the run read may have been confirmed by its preview; that is forgotten too.
            if answer == "import" {
                labels.push((sheet_memory_key(name), Some(SHEET_CONFIRMED.into())));
            }
        }
        let used = (sheet["columns"].as_array().into_iter().flatten())
            .filter(|c| matches!(c["source"].as_str(), Some("operator" | "remembered")));
        for column in used {
            if let Some(label) = column["label"].as_str() {
                labels.push((memory_key(label), column["target"].as_str().map(Into::into)));
                // An exit heading a person left out is kept beside its answer too.
                labels.push((exit_day_memory_key(label), None));
            }
        }
        for exit in sheet["exit_columns"].as_array().into_iter().flatten() {
            if let (Some(label), Some(day)) = (exit["label"].as_str(), exit["day"].as_str()) {
                labels.push((exit_day_memory_key(label), Some(day.into())));
            }
        }
    }
    let (keys, targets): (Vec<_>, Vec<_>) = labels.into_iter().unzip();
    // A run's labels are written by its preview, in the transaction that stamps its creation.
    sqlx::query(
        "DELETE FROM import_column_memory m USING data_import_runs r, \
                unnest($3::text[], $4::text[]) AS k(header_key, target) \
          WHERE m.org_id = $1 AND r.org_id = $1 AND r.id = $2 AND m.header_key = k.header_key \
            AND m.target IS NOT DISTINCT FROM k.target AND m.updated_at <= r.created_at",
    )
    .bind(org)
    .bind(run)
    .bind(&keys)
    .bind(&targets)
    .execute(tx.as_mut())
    .await?;
    let Some(decisions) = decisions else {
        return Ok(());
    };
    let decisions: Decisions = serde_json::from_value(decisions)
        .map_err(|_| HrError::internal("stored import decisions are unreadable"))?;
    let rows = value_rows(&decisions);
    let fields: Vec<&str> = rows.iter().map(|r| r.0).collect();
    let values: Vec<&str> = rows.iter().map(|r| r.1.as_str()).collect();
    let mapped: Vec<Option<String>> = rows.into_iter().map(|r| r.2).collect();
    // Its values are written by each settle step, which also stamps the step's effects.
    sqlx::query(
        "DELETE FROM import_value_memory m \
          USING unnest($3::text[], $4::text[], $5::text[]) AS k(field, source_value, mapped) \
          WHERE m.org_id = $1 AND m.field = k.field AND m.source_value = k.source_value \
            AND m.mapped IS NOT DISTINCT FROM k.mapped \
            AND m.updated_at <= COALESCE( \
                (SELECT max(f.created_at) FROM import_run_effects f WHERE f.org_id = $1 AND f.run_id = $2), \
                (SELECT r.applied_at FROM data_import_runs r WHERE r.org_id = $1 AND r.id = $2))",
    )
    .bind(org)
    .bind(run)
    .bind(&fields)
    .bind(&values)
    .bind(&mapped)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
