// SPDX-License-Identifier: LicenseRef-Proprietary
//! A sheet of rows without a name is read once, however many there are. Rows are synthetic.
#![allow(clippy::unwrap_used)]

use console_platform_test_support::seed_org_and_super_admin;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use super::{ROWS, nameless_rows};

/// A run of `rows` rows without a name, and one the parse did not note.
async fn run_of(pool: &PgPool, org: Uuid, rows: i32) -> Uuid {
    let profile = json!({
        "columns": [
            {"normalized_header": "name", "target": "name"},
            {"normalized_header": "no", "target": "employee_number"},
        ],
        "notes": (1..=rows)
            .map(|row| json!({"reason": "name_missing", "blocking": false, "sheet": "S", "row": row, "cell": format!("A{row}")}))
            .collect::<Vec<_>>(),
    });
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO data_import_runs (org_id, entity_type, status, source_filename, source_format, \
           source_sha256, mapping_profile) \
         VALUES ($1, 'employee_hr', 'PREVIEWED', 'f.xlsx', 'xlsx', repeat('a', 64), $2) RETURNING id",
    )
    .bind(org)
    .bind(profile)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO data_import_rows (org_id, run_id, source_sheet, source_row, source_key, row_status, raw_row) \
         SELECT $1, $2, 'S', n, 'S:' || n, 'PRESERVED', jsonb_build_object('no', 'E-' || n) \
           FROM generate_series(1, $3 + 1) n",
    )
    .bind(org)
    .bind(run)
    .bind(rows)
    .execute(pool)
    .await
    .unwrap();
    run
}

/// Blocks a statement reads, those of a long value unpacked again for a row included.
async fn blocks(pool: &PgPool, statement: &str, org: Uuid, run: Uuid) -> i64 {
    let explained = format!("EXPLAIN (ANALYZE, BUFFERS, TIMING OFF, FORMAT JSON) {statement}");
    let plan: Value = sqlx::query_scalar(sqlx::AssertSqlSafe(explained))
        .bind(org)
        .bind(run)
        .fetch_one(pool)
        .await
        .unwrap();
    let count = |key: &str| plan[0]["Plan"][key].as_i64().unwrap();
    count("Shared Hit Blocks") + count("Shared Read Blocks")
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rows_without_a_name_are_read_without_unpacking_the_notes_for_each(pool: PgPool) {
    let org = Uuid::new_v4();
    seed_org_and_super_admin(&pool, org, "nameless").await;
    let run = run_of(&pool, org, 2_000).await;
    let mut tx = pool.begin().await.unwrap();
    let told = nameless_rows(&mut tx, org, run).await.unwrap();
    // The row the parse did not note names nobody either, and is no row left out.
    assert_eq!(told.len(), 2_000);
    assert_eq!(
        (
            told[0].source_key.as_str(),
            told[0].employee_number.as_deref()
        ),
        ("S:1", Some("E-1"))
    );
    let read = blocks(&pool, ROWS, org, run).await;
    assert!(read <= 2_000, "blocks read for 2,000 rows: {read}");
}
