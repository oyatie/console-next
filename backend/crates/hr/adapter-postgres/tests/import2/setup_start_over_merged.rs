// SPDX-License-Identifier: LicenseRef-Proprietary
//! Start over removes people resolved as one person, whichever of their records comes first.
//! Synthetic data.

use sqlx::PgPool;
use uuid::Uuid;

use crate::setup_org::{count, dry, roster};
use crate::setup_start_over::{importer, start_over};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn people_merged_in_a_chain_go_in_any_order(pool: PgPool) {
    let i = importer(pool).await;
    let (run, first) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(run, &first.dry_run_digest).await.unwrap();
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM employees WHERE org_id = $1 ORDER BY id")
            .bind(i.org())
            .fetch_all(&i.owner)
            .await
            .unwrap();
    // Each record sorts before the one merged into it, and the middle one is both.
    crate::setup_removal_merge::merge(&i, ids[2], ids[1]).await;
    crate::setup_removal_merge::merge(&i, ids[1], ids[0]).await;

    let job = start_over(&i).await;
    assert_eq!(job.state, "done", "{:?}", job.error);
    let left = "SELECT count(*) FROM employees WHERE org_id = $1 AND voided_at IS NULL";
    assert_eq!(count(&i, left).await, 0);
}
