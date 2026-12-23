// SPDX-License-Identifier: LicenseRef-Proprietary
//! Provision the real job queue in a disposable SQLx test database.
use sqlx::{Connection, PgConnection, PgPool, postgres::PgConnectOptions};

pub async fn provision(owner: &PgPool) {
    // Use the adapter's real queue setup so the production worker stays running.
    sqlx::raw_sql(
        "DO $$ BEGIN EXECUTE format('ALTER DATABASE %I OWNER TO console_app', current_database()); END $$",
    )
    .execute(owner)
    .await
    .unwrap();
    let options: PgConnectOptions = std::env::var("CONSOLE_APALIS_OWNER_DATABASE_URL")
        .expect("disposable migration-owner URL is required")
        .parse()
        .unwrap();
    let mut migration = PgConnection::connect_with(
        &options.database(owner.connect_options().get_database().unwrap()),
    )
    .await
    .unwrap();
    console_platform_jobs::migrate_and_reconcile_apalis_postgres(&mut migration)
        .await
        .unwrap();
    migration.close().await.unwrap();
}
