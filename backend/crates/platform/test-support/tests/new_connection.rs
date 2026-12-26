// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
//! Whoever counts the statements of a request does not count what the test pool runs on a
//! connection that it opens meanwhile.
#[allow(dead_code)]
#[path = "../../../hr/adapter-postgres/tests/support/trail_queries.rs"]
mod trail_queries;

use console_platform_test_support::{MIGRATOR, runtime_role_pool};
use sqlx::PgPool;
use tracing::instrument::WithSubscriber;

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_connection_opened_while_statements_are_counted_adds_none(owner: PgPool) {
    let pool = runtime_role_pool(&owner).await;
    let _busy = pool.acquire().await.unwrap();
    assert_eq!(pool.size(), 1, "the next one has to be opened");
    let queries = trail_queries::Queries::default();
    let (role, limit): (String, String) =
        sqlx::query_as("SELECT current_user::text, current_setting('transaction_timeout')")
            .fetch_one(&pool)
            .with_subscriber(queries.clone())
            .await
            .unwrap();
    assert_eq!(pool.size(), 2);
    assert_eq!((role.as_str(), limit.as_str()), ("console_rt", "45s"));
    assert_eq!(queries.statements().len(), 1, "{:?}", queries.statements());
}
