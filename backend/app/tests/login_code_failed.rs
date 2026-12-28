// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Three wrong birth dates beside a first sign-in code end it, and whoever hands out logins is told whose it was
//! until that person has a new one.

mod period_unlock_support;

use console_kernel_core::OrgId;
use console_platform_provisioning::{BootstrapCredentialStore, ProvisioningError};
use console_platform_test_support::soft_passkey::passkey_service;
use http::StatusCode;
use period_unlock_support::{admin, read, router};
use serde_json::Value;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

async fn code(owner: &PgPool, account: Uuid) -> String {
    let mut tx = owner.begin().await.unwrap();
    let (issue, _) = BootstrapCredentialStore::default()
        .issue_first_sign_in_tx(
            &mut tx,
            None,
            account,
            OrgId::one(),
            OffsetDateTime::now_utc(),
            Duration::hours(24),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    issue.token.as_str().to_owned()
}

async fn wrong_date(owner: &PgPool, code: &str) {
    let mut tx = owner.begin().await.unwrap();
    let refused = BootstrapCredentialStore::default()
        .redeem_otp_with_birth_date_in_tx(&mut tx, code, Some("900308"), OffsetDateTime::now_utc())
        .await;
    assert!(matches!(refused, Err(ProvisioningError::WrongBirthDate)));
    tx.commit().await.unwrap();
}

async fn told(service: &axum::Router, token: &str) -> Vec<Value> {
    let (status, inbox) = read(service, "/api/v1/me/action-inbox?limit=100", token).await;
    assert_eq!(status, StatusCode::OK, "{inbox}");
    let items = inbox["items"].as_array().unwrap();
    (items.iter())
        .filter(|item| item["kind"] == "login_code_failed")
        .cloned()
        .collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_code_used_up_by_wrong_birth_dates_reaches_whoever_hands_out_logins(owner: PgPool) {
    let (service, issuer) = router(&owner).await;
    let boss = admin(&owner, &passkey_service(), &issuer, "Office Lead").await;
    let org = *OrgId::one().as_uuid();
    let account: Uuid = sqlx::query_scalar(
        "WITH cook AS (INSERT INTO employees (org_id, company, name, birth_date, employment_status, \
                source_filename, source_sheet, source_row, source_key) \
              VALUES ($1, 'Co', 'Cook One', '1990-03-07', 'ACTIVE', 'test', 'test', 1, 'cook') RETURNING id) \
         INSERT INTO users (display_name, roles, org_id, employee_id) SELECT 'Cook One', '{}', $1, id FROM cook RETURNING id",
    )
    .bind(org)
    .fetch_one(&owner)
    .await
    .unwrap();

    let first = code(&owner, account).await;
    for _ in 0..2 {
        wrong_date(&owner, &first).await;
    }
    assert!(told(&service, &boss.token).await.is_empty(), "one try left");
    wrong_date(&owner, &first).await;
    let items = told(&service, &boss.token).await;
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0]["title"], "Cook One");
    assert_eq!(items[0]["links"][0]["kind"], "user");
    assert_eq!(items[0]["links"][0]["id"], account.to_string());
    // Every wrong date is written down under the person whose code it was.
    let written: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND actor IS NULL \
            AND action = 'auth.otp.birth_date_failed' AND target_type = 'user' AND target_id = $2::text",
    )
    .bind(org)
    .bind(account)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(written, 3);

    code(&owner, account).await;
    assert!(
        told(&service, &boss.token).await.is_empty(),
        "a new code settles it"
    );
}
