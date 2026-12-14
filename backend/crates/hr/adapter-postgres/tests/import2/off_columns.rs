// SPDX-License-Identifier: LicenseRef-Proprietary
//! A column the import does not map (a free-text remark, a column of values
//! under no header) is read to show the person what the file holds and is
//! never kept: not in the run's rows, its plan, its review, the people it
//! creates or the audit trail.

use console_hr_domain::import::detect::WorkbookMappingRequest;
use sqlx::PgPool;

use crate::harness::{decisions, grid, importer};

const MARK: &str = "OFFCOLUMNMARK";

/// Every row of every table that holds `MARK` anywhere, as `table: count`.
async fn holding_mark(pool: &PgPool) -> Vec<String> {
    let tables: Vec<(String, String)> = sqlx::query_as(
        "SELECT table_schema, table_name FROM information_schema.tables \
         WHERE table_type = 'BASE TABLE' \
           AND table_schema NOT IN ('pg_catalog', 'information_schema')",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut found = Vec::new();
    for (schema, table) in tables {
        let sql = format!(
            "SELECT count(*) FROM \"{schema}\".\"{table}\" t WHERE t::text LIKE '%{MARK}%'"
        );
        let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .fetch_one(pool)
            .await
            .unwrap();
        if count > 0 {
            found.push(format!("{schema}.{table}: {count}"));
        }
    }
    found
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_unmapped_column_is_shown_once_and_never_kept(pool: PgPool) {
    let i = importer(pool.clone()).await;
    let remark = format!("{MARK} remark");
    let unlabelled = format!("{MARK} unlabelled");
    let sheet = grid(
        "Roster",
        &[
            (0, 0, "Employee Name"),
            (0, 1, "Hire Date"),
            (0, 2, "Remarks"),
            (1, 0, "Avery Stone"),
            (1, 1, "2024-03-04"),
            (1, 2, &remark),
            (1, 3, &unlabelled),
            (2, 0, "Blair Hart"),
            (2, 1, "2023-01-02"),
        ],
    );
    let preview = i
        .preview("off.xlsx", &[sheet], &WorkbookMappingRequest::default())
        .await
        .unwrap();
    let columns = &preview.sheets[0]["columns"];
    let target_of = |letter: &str| {
        columns
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["column"] == letter)
            .map(|c| c["target"].clone())
    };
    assert_eq!(target_of("C"), Some(serde_json::Value::Null), "{columns}");
    // The unlabelled column is listed only where the person names it; mapped, never.
    assert!(target_of("D").is_none_or(|t| t.is_null()), "{columns}");
    let plan = i.dry_run(preview.run_id, decisions()).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    i.apply(preview.run_id, &plan.dry_run_digest).await.unwrap();
    assert_eq!(
        i.count("SELECT count(*) FROM employees WHERE org_id = $1")
            .await,
        2
    );
    assert_eq!(holding_mark(&pool).await, Vec::<String>::new());
}
