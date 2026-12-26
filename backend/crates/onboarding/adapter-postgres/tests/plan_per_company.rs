// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A company's setup counts are planned for that company, whoever used the connection before.
mod common;
use common::*;
use console_onboarding_adapter_postgres::PgOnboardingStore;
use sqlx::{PgPool, postgres::PgPoolOptions};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_setup_reads_over_people_leave_no_plan_for_the_next_company(owner: PgPool) {
    let (_, actor) = tenant(&owner).await;
    // One connection, as the runtime role uses it: what it has prepared is asked on the same session.
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .after_connect(|connection, _| {
            Box::pin(async move {
                sqlx::query("SET ROLE console_rt")
                    .execute(connection)
                    .await?;
                Ok(())
            })
        })
        .connect_with((*owner.connect_options()).clone())
        .await
        .unwrap();
    let store = PgOnboardingStore::new(pool.clone());
    store.preview(&actor).await.unwrap();
    store.checklist(&actor).await.unwrap();
    let prepared: Vec<String> = sqlx::query_scalar(
        "SELECT statement FROM pg_prepared_statements WHERE statement ~ 'employees|employment_assignments' ORDER BY 1",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let prepared: Vec<&str> = prepared
        .iter()
        .filter(|statement| !statement.contains("pg_prepared_statements"))
        .map(|statement| statement.get(..120).unwrap_or(statement))
        .collect();
    assert!(
        prepared.is_empty(),
        "kept for the next company: {prepared:#?}"
    );
}
