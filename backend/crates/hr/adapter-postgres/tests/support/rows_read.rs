// SPDX-License-Identifier: LicenseRef-Proprietary
//! How many table rows a request reads, from Postgres' own counters: a bound that does not grow
//! with the tenant proves a bulk path linear without timing it.
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

/// One `console_rt` connection: what runs on it is published by one [`flush`].
pub async fn one_connection(owner: &PgPool) -> PgPool {
    PgPoolOptions::new()
        .max_connections(1)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET ROLE console_rt")
                    .execute(conn)
                    .await
                    .map(|_| ())
            })
        })
        .connect_with(owner.connect_options().as_ref().clone())
        .await
        .unwrap()
}

/// Publishes the connection's pending table statistics. Only the test's session user may.
pub async fn flush(one: &PgPool) {
    let mut conn = one.acquire().await.unwrap();
    for sql in [
        "RESET ROLE",
        "SELECT pg_stat_force_next_flush()",
        "SET ROLE console_rt",
    ] {
        sqlx::query(sql).execute(&mut *conn).await.unwrap();
    }
}

/// Rows read so far per table, by sequential and index scans.
pub async fn rows_read(owner: &PgPool) -> Vec<(String, i64)> {
    sqlx::query_as(
        "SELECT relname::text, (COALESCE(seq_tup_read, 0) + COALESCE(idx_tup_fetch, 0))::bigint \
         FROM pg_stat_user_tables ORDER BY relname",
    )
    .fetch_all(owner)
    .await
    .unwrap()
}

/// The rows each table gained between two readings, largest first, and their total.
pub fn read_between(
    before: &[(String, i64)],
    after: &[(String, i64)],
) -> (i64, Vec<(String, i64)>) {
    let before: std::collections::BTreeMap<_, _> = before.iter().cloned().collect();
    let mut tables: Vec<(String, i64)> = after
        .iter()
        .map(|(table, rows)| {
            (
                table.clone(),
                rows - before.get(table).copied().unwrap_or(0),
            )
        })
        .filter(|(_, rows)| *rows > 0)
        .collect();
    tables.sort_by_key(|(_, rows)| std::cmp::Reverse(*rows));
    (tables.iter().map(|(_, rows)| rows).sum(), tables)
}
