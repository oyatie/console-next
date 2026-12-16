// SPDX-License-Identifier: LicenseRef-Proprietary
//! A roster's home address, personal email and note, staged apart from the stored row as
//! the mobile phone is (`phones`): their headers are restricted, so the cells never reach
//! `raw_row`, `canonical_row` or the dry run in clear. The plan reads them here, the
//! settle takes each as it records it, the last settle chunk drops what is left (held,
//! refused and excluded rows), and an abandoned run's values go at the staged-identity TTL.

use std::collections::BTreeMap;

use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;

/// `(source_key, field, value)` of a run's staged facts, each in the form the record keeps.
pub type StagedFact = (String, String, String);

/// Stages a run's facts.
pub async fn stage(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
    facts: &[StagedFact],
) -> Result<(), HrError> {
    if facts.is_empty() {
        return Ok(());
    }
    let keys: Vec<&String> = facts.iter().map(|(k, _, _)| k).collect();
    let fields: Vec<&String> = facts.iter().map(|(_, f, _)| f).collect();
    let values: Vec<&String> = facts.iter().map(|(_, _, v)| v).collect();
    sqlx::query(
        "INSERT INTO data_import_row_facts (org_id, run_id, source_key, field, value) \
         SELECT $1, $2, k, f, v FROM unnest($3::TEXT[], $4::TEXT[], $5::TEXT[]) AS t(k, f, v) \
         ON CONFLICT (org_id, run_id, source_key, field) DO UPDATE SET value = EXCLUDED.value",
    )
    .bind(org)
    .bind(run)
    .bind(&keys)
    .bind(&fields)
    .bind(&values)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// The staged fact names of a run by row, for the plan (the values are never read there).
pub async fn run_facts(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
) -> Result<BTreeMap<String, Vec<String>>, HrError> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT source_key, field FROM data_import_row_facts WHERE org_id = $1 AND run_id = $2 \
         ORDER BY source_key, field",
    )
    .bind(org)
    .bind(run)
    .fetch_all(tx.as_mut())
    .await?;
    let mut by_row: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (key, field) in rows {
        by_row.entry(key).or_default().push(field);
    }
    Ok(by_row)
}

/// Takes the staged facts of `keys` (deleted here: the settle records them in the same
/// transaction or leaves them unwritten).
pub async fn take(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
    keys: &[String],
) -> Result<BTreeMap<(String, String), String>, HrError> {
    let taken: Vec<(String, String, String)> = sqlx::query_as(
        "DELETE FROM data_import_row_facts WHERE org_id = $1 AND run_id = $2 \
           AND source_key = ANY($3) RETURNING source_key, field, value",
    )
    .bind(org)
    .bind(run)
    .bind(keys)
    .fetch_all(tx.as_mut())
    .await?;
    Ok(taken.into_iter().map(|(k, f, v)| ((k, f), v)).collect())
}

/// Drops what is left of a run's staged facts, or every tenant run's older than `days`
/// (`run: None`).
pub async fn drop_staged(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Option<Uuid>,
    days: i32,
) -> Result<(), HrError> {
    sqlx::query(
        "DELETE FROM data_import_row_facts WHERE org_id = $1 \
           AND (run_id = $2 OR ($2 IS NULL AND created_at < now() - make_interval(days => $3)))",
    )
    .bind(org)
    .bind(run)
    .bind(days)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// Whether a staged value says what the record holds: an address by its road address.
pub fn same(field: &str, recorded: Option<&str>, row: Option<&str>) -> bool {
    let road = |json: &str| {
        serde_json::from_str::<serde_json::Value>(json)
            .ok()
            .and_then(|v| {
                v["road_addr_part1"]
                    .as_str()
                    .map(|r| r.split_whitespace().collect::<Vec<_>>().join(" "))
            })
    };
    match (field, recorded, row) {
        ("address", Some(on_file), Some(row)) => {
            road(on_file).is_some_and(|r| Some(r) == road(row))
        }
        (_, Some(on_file), Some(row)) => on_file == row,
        _ => false,
    }
}
