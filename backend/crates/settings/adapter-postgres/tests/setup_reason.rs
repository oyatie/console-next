// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Owner rule: during SETUP a setting changes with no reason asked; the row records SETUP_ENTRY.
//! After go-live the same change without a reason is refused as before.
mod settings_support;
use serde_json::json;
use settings_support::*;
use sqlx::PgPool;

async fn reasons(pool: &PgPool, org: uuid::Uuid) -> Vec<String> {
    sqlx::query_scalar("SELECT reason_code FROM tenant_setting_overrides WHERE org_id = $1")
        .bind(org)
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_change_without_a_reason_records_the_setup_reason(pool: PgPool) {
    let (actor, store) = tenant(&pool).await;
    let mut cmd = change(json!(20), None);
    cmd.reason_code = String::new();
    cmd.reason_note = None;
    // The sheet plans first: the plan asks no reason in setup either.
    let plan = store
        .plan_setting(actor, cmd.clone(), |_| Ok(()))
        .await
        .unwrap();
    assert!(!plan.requires.reason);
    store
        .change_setting(actor, cmd, None, audit(), |_| Ok(()))
        .await
        .unwrap();
    assert_eq!(reasons(&pool, *actor.org.as_uuid()).await, ["SETUP_ENTRY"]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_change_without_a_reason_is_refused(pool: PgPool) {
    let (actor, store) = tenant(&pool).await;
    go_live(&pool, actor).await;
    let mut cmd = change(json!(20), None);
    cmd.reason_code = String::new();
    cmd.reason_note = None;
    let refused = store
        .change_setting(actor, cmd, None, audit(), |_| Ok(()))
        .await;
    assert_eq!(code(refused), "reason_code_invalid");
    assert!(reasons(&pool, *actor.org.as_uuid()).await.is_empty());
}
