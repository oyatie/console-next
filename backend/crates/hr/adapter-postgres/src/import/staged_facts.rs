// SPDX-License-Identifier: LicenseRef-Proprietary
//! A roster's home address, personal email and note, staged apart from the stored row as
//! the mobile phone is (`phones`): their headers are restricted, so the cells never reach
//! `raw_row`, `canonical_row` or the dry run in clear. The plan reads them here, the
//! settle takes each as it records it, the last settle chunk drops what is left (held,
//! refused and excluded rows), and an abandoned run's values go at the staged-identity TTL.

use std::collections::BTreeMap;

use console_hr_domain::import::facts::read_staged;
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;

/// `(source_key, field, value)` of a run's staged facts, each in the form the record keeps.
pub type StagedFact = (String, String, String);

/// A staged fact cell in the form the record keeps: an address through the register's
/// own address check.
pub(super) fn staged_value(target: &str, text: &str) -> Option<String> {
    let value = read_staged(target, text)?;
    let value = if target == "address" {
        let checked =
            crate::register_facts::normalize("address", &serde_json::Value::String(value))
                .ok()??;
        crate::import::fact_catalogs::canonical_address(&checked)?
    } else {
        value
    };
    // The stage's own bound (data_import_row_facts.value).
    (value.chars().count() <= 2000).then_some(value)
}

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
         SELECT $1, $2, k, f, v FROM unnest($3::TEXT[], $4::TEXT[], $5::TEXT[]) AS t(k, f, v)",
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

/// The staged facts of a run by row, field to value, for the plan to weigh (read, not taken).
pub async fn run_facts(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
) -> Result<BTreeMap<String, BTreeMap<String, String>>, HrError> {
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT source_key, field, value FROM data_import_row_facts WHERE org_id = $1 AND run_id = $2",
    )
    .bind(org)
    .bind(run)
    .fetch_all(tx.as_mut())
    .await?;
    let mut by_row: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (key, field, value) in rows {
        by_row.entry(key).or_default().insert(field, value);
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
