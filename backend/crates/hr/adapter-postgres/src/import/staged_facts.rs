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
    match (field, recorded, row) {
        ("address", Some(on_file), Some(row)) => {
            let read = |json: &str| serde_json::from_str::<serde_json::Value>(json).ok();
            let (Some(on_file), Some(row)) = (read(on_file), read(row)) else {
                return false;
            };
            let part = |key: &str| on_file[key].as_str().unwrap_or_default();
            // Letters and digits alone: spacing, commas and brackets differ between spellings.
            let bare = |text: &str| {
                text.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
            };
            let typed = bare(row["road_addr_part1"].as_str().unwrap_or_default());
            let (road, dong, detail) = (
                part("road_addr_part1"),
                part("road_addr_part2"),
                part("detail"),
            );
            // The row's one line against the recorded address as it could be typed: the road
            // address alone or with its dong part and its detail, in either order.
            let forms = [
                road.to_owned(),
                format!("{road}{dong}"),
                format!("{road}{detail}"),
                format!("{road}{dong}{detail}"),
                format!("{road}{detail}{dong}"),
                part("as_printed").to_owned(),
            ];
            !typed.is_empty() && forms.iter().any(|form| bare(form) == typed)
        }
        (_, Some(on_file), Some(row)) => on_file == row,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_address_typed_with_its_detail_is_the_recorded_one() {
        let recorded = r#"{"source":"JUSO","road_addr_part1":"Seoul Gangnam-gu Teheran-ro 152","road_addr_part2":"(Yeoksam-dong)","detail":"101-202","zip_no":"06236"}"#;
        let row =
            |text: &str| format!(r#"{{"source":"MANUAL_UNVERIFIED","road_addr_part1":"{text}"}}"#);
        for typed in [
            "Seoul Gangnam-gu Teheran-ro 152",
            "Seoul  Gangnam-gu Teheran-ro 152 101-202",
            "Seoul Gangnam-gu Teheran-ro 152 (Yeoksam-dong) 101-202",
            "Seoul Gangnam-gu Teheran-ro 152, 101-202(Yeoksam-dong)",
        ] {
            assert!(
                super::same("address", Some(recorded), Some(&row(typed))),
                "{typed}"
            );
        }
        assert!(!super::same(
            "address",
            Some(recorded),
            Some(&row("Seoul Gangnam-gu Teheran-ro 153"))
        ));
        assert!(!super::same(
            "address",
            None,
            Some(&row("Seoul Gangnam-gu Teheran-ro 152"))
        ));
        assert!(super::same("register_note", Some("a"), Some("a")));
    }
}
