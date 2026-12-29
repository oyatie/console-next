// SPDX-License-Identifier: LicenseRef-Proprietary
//! A sheet of rows without a name is read once, however many there are. Rows are synthetic.
#![allow(clippy::unwrap_used)]

use console_platform_test_support::seed_org_and_super_admin;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use super::{PROFILE, ROWS, nameless_rows};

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

/// Rows every step of the statement's plan handed on, each time it ran.
async fn read(pool: &PgPool, statement: &str, org: Uuid, run: Uuid) -> f64 {
    fn steps(node: &Value) -> f64 {
        let count = |key: &str| node[key].as_f64().unwrap_or_default();
        let below = node["Plans"].as_array().into_iter().flatten().map(steps);
        (count("Actual Rows") + count("Rows Removed by Filter")) * count("Actual Loops")
            + below.sum::<f64>()
    }
    let explained = format!("EXPLAIN (ANALYZE, TIMING OFF, FORMAT JSON) {statement}");
    let plan: Value = sqlx::query_scalar(sqlx::AssertSqlSafe(explained))
        .bind(org)
        .bind(run)
        .fetch_one(pool)
        .await
        .unwrap();
    steps(&plan[0]["Plan"])
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rows_without_a_name_cost_their_number_and_not_its_square(pool: PgPool) {
    let org = Uuid::new_v4();
    seed_org_and_super_admin(&pool, org, "nameless").await;
    let mut cost = Vec::new();
    for rows in [100, 1_000] {
        let run = run_of(&pool, org, rows).await;
        let mut tx = pool.begin().await.unwrap();
        let told = nameless_rows(&mut tx, org, run).await.unwrap();
        // The row the parse did not note names nobody either, and is no row left out.
        assert_eq!(told.len(), usize::try_from(rows).unwrap());
        assert_eq!(
            (
                told[0].source_key.as_str(),
                told[0].employee_number.as_deref()
            ),
            ("S:1", Some("E-1"))
        );
        cost.push(read(&pool, PROFILE, org, run).await + read(&pool, ROWS, org, run).await);
    }
    assert!(cost[1] <= cost[0] * 11.0, "rows read: {cost:?}");
}
