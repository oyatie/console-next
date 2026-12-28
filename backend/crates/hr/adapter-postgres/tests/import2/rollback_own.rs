// SPDX-License-Identifier: LicenseRef-Proprietary
//! The import's later writes leave the own record as it is too: its home workplace stays open.
use super::rollback_home_branch::{branches, stage, workplace};
use super::*;
use crate::own_row::link;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_import_fills_no_home_workplace_on_the_own_record(pool: PgPool) {
    let i = importer(pool).await;
    let place = workplace(&i, None).await;
    let (run, digest) = stage(&i, 2, "Assistant").await;
    i.apply(run, &digest).await.unwrap();
    let own = "SELECT id FROM employees WHERE org_id = $1 ORDER BY employee_number LIMIT 1";
    let own: Uuid = sqlx::query_scalar(own)
        .bind(i.org())
        .fetch_one(&i.owner)
        .await
        .unwrap();
    link(&i, own).await;
    sqlx::query("UPDATE workplaces SET default_branch_id = $3 WHERE org_id = $1 AND id = $2")
        .bind(i.org())
        .bind(place)
        .bind(i.f.branch)
        .execute(&i.owner)
        .await
        .unwrap();
    let (run, digest) = stage(&i, 2, "Manager").await;
    i.apply(run, &digest).await.unwrap();
    assert_eq!(branches(&i).await, [None, Some(i.f.branch)]);
}
