// SPDX-License-Identifier: LicenseRef-Proprietary
//! A run never applied keeps its staged home address, personal email and note only until
//! the staged-identity TTL.

use sqlx::PgPool;

use crate::harness::importer;
use crate::roster_facts::{run, staged};

/// A run never applied keeps its staged values only until the staged-identity TTL: the
/// next preview of the tenant drops what is older.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_abandoned_run_keeps_its_staged_facts_only_until_the_ttl(pool: PgPool) {
    let i = importer(pool).await;
    let rows: &[&str] = &["T-1|Tess Park|2024-03-04|||||||||Old note||tess@example.com||"];
    let (abandoned, _) = run(&i, rows).await;
    assert_eq!(staged(&i).await, 2);
    sqlx::query("UPDATE data_import_row_facts SET created_at = now() - interval '400 days' WHERE run_id = $1")
        .bind(abandoned)
        .execute(&i.owner)
        .await
        .unwrap();
    let (_, _) = run(&i, rows).await;
    assert_eq!(
        i.count(&format!("SELECT count(*) FROM data_import_row_facts WHERE org_id = $1 AND run_id = '{abandoned}'"))
            .await,
        0
    );
    assert_eq!(staged(&i).await, 2, "the fresh run's own values stay");
}
