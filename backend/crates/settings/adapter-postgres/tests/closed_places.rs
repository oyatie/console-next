// SPDX-License-Identifier: LicenseRef-Proprietary
//! What was planned for a place that closed since.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod settings_support;
use console_platform_db::with_org_conn;
use console_settings_adapter_postgres::{PgSettingsError, planned_loosenings_in_tx};
use serde_json::json;
use settings_support::*;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_loosening_planned_for_a_place_that_closed_since_asks_nobody(pool: PgPool) {
    let (actor, store) = tenant(&pool).await;
    let (_, workplace) = scopes(&pool, actor).await;
    // While a company is being set up nothing is planned: every change holds at once.
    go_live(&pool, actor).await;
    let mut cmd = change(
        json!(60),
        Some(OffsetDateTime::now_utc() + time::Duration::days(3)),
    );
    cmd.scope_entity_id = Some(workplace);
    store
        .change_setting(actor, cmd, None, audit(), |_| Ok(()))
        .await
        .unwrap();
    let shown = async || {
        with_org_conn::<_, _, PgSettingsError>(store.pool(), actor.org, move |tx| {
            Box::pin(async move {
                Ok(
                    planned_loosenings_in_tx(tx.as_mut(), actor.org, Uuid::new_v4())
                        .await?
                        .len(),
                )
            })
        })
        .await
        .unwrap()
    };
    assert_eq!(shown().await, 1);
    // rls-arming: ok test fixture closes the place as owner
    sqlx::query("UPDATE workplaces SET closed_on = CURRENT_DATE WHERE id = $1")
        .bind(workplace)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(shown().await, 0);
}
