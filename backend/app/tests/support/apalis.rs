// SPDX-License-Identifier: LicenseRef-Proprietary
//! Provision the real job queue in a disposable SQLx test database.
use sqlx::PgPool;

pub async fn provision(owner: &PgPool) {
    // Use the adapter's real queue setup so the production worker stays running.
    sqlx::raw_sql(
        "DO $$ BEGIN EXECUTE format('ALTER DATABASE %I OWNER TO console_app', current_database()); END $$",
    )
    .execute(owner)
    .await
    .unwrap();
    // Never by console_app's password: it belongs to the whole server, and other suites change it.
    let mut migration = owner.acquire().await.unwrap().detach();
    sqlx::query("SET SESSION AUTHORIZATION console_app")
        .execute(&mut migration)
        .await
        .unwrap();
    console_platform_jobs::migrate_and_reconcile_apalis_postgres(&mut migration)
        .await
        .unwrap();
}
