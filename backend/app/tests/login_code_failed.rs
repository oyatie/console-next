// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Three wrong birth dates beside a first sign-in code end it, and whoever hands out logins is told whose it was
//! until that person has a new one.

mod period_unlock_support;

use console_kernel_core::OrgId;
use console_platform_provisioning::{BootstrapCredentialStore, ProvisioningError};
use console_platform_test_support::soft_passkey::passkey_service;
use http::StatusCode;
use period_unlock_support::{admin, read, router, session_token};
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

async fn employee(owner: &PgPool, name: &str, branch: Option<Uuid>) -> Uuid {
    let mut tx = owner.begin().await.unwrap();
    // The home branch is command-only; the fixture writes past its guard.
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, birth_date, employment_status, home_branch_id, \
                source_filename, source_sheet, source_row, source_key) \
         VALUES ($1, 'Co', $2, '1990-03-07', 'ACTIVE', $3, 'test', 'test', 1, $2) RETURNING id",
    )
    .bind(OrgId::one().as_uuid())
    .bind(name)
    .bind(branch)
    .fetch_one(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    employee
}

/// Somebody with a login and no role, at home in `branch` when one is given.
async fn cook(owner: &PgPool, name: &str, branch: Option<Uuid>) -> Uuid {
    let employee = employee(owner, name, branch).await;
    sqlx::query_scalar(
        "INSERT INTO users (display_name, roles, org_id, employee_id) VALUES ($2, '{}', $1, $3) RETURNING id",
    )
    .bind(OrgId::one().as_uuid())
    .bind(name)
    .bind(employee)
    .fetch_one(owner)
    .await
    .unwrap()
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
    let account = cook(&owner, "Cook One", None).await;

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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_manager_of_one_workplace_is_told_only_of_the_logins_that_are_theirs_to_renew(
    owner: PgPool,
) {
    let (service, issuer) = router(&owner).await;
    let org = *OrgId::one().as_uuid();
    let region: Uuid =
        sqlx::query_scalar("INSERT INTO regions (org_id, name) VALUES ($1, 'Region') RETURNING id")
            .bind(org)
            .fetch_one(&owner)
            .await
            .unwrap();
    let mut branches = Vec::new();
    for name in ["Here", "There"] {
        let branch: Uuid = sqlx::query_scalar(
            "INSERT INTO branches (org_id, region_id, name) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(org)
        .bind(region)
        .bind(name)
        .fetch_one(&owner)
        .await
        .unwrap();
        branches.push(branch);
    }
    let manager: Uuid = sqlx::query_scalar(
        "INSERT INTO users (org_id, display_name, roles) VALUES ($1, 'Site Lead', '{ADMIN}') RETURNING id",
    )
    .bind(org)
    .fetch_one(&owner)
    .await
    .unwrap();
    sqlx::query("INSERT INTO user_branches (org_id, user_id, branch_id) VALUES ($1, $2, $3)")
        .bind(org)
        .bind(manager)
        .bind(branches[0])
        .execute(&owner)
        .await
        .unwrap();
    for (name, branch) in [
        ("Cook Here", Some(branches[0])),
        ("Cook There", Some(branches[1])),
        ("Cook Nowhere", None),
        ("Cook Of Both", Some(branches[0])),
    ] {
        let account = cook(&owner, name, branch).await;
        if name == "Cook Of Both" {
            let second_job = employee(&owner, "Cook Of Both, evenings", Some(branches[1])).await;
            sqlx::query(
                "INSERT INTO employee_person_bindings (org_id, employee_id, person_id, payload_digest, origin) \
                 SELECT b.org_id, $2, b.person_id, b.payload_digest, 'binding' FROM employee_person_bindings b \
                   JOIN users u ON u.org_id = b.org_id AND u.employee_id = b.employee_id WHERE u.id = $1",
            )
            .bind(account)
            .bind(second_job)
            .execute(&owner)
            .await
            .unwrap();
        }
        let used_up = code(&owner, account).await;
        for _ in 0..3 {
            wrong_date(&owner, &used_up).await;
        }
    }

    let token = session_token(&owner, &issuer, OrgId::one(), manager, "ADMIN").await;
    let boss = admin(&owner, &passkey_service(), &issuer, "Office Lead").await;
    for (token, names) in [
        (&token, &["Cook Here"][..]),
        (
            &boss.token,
            &["Cook Here", "Cook Nowhere", "Cook Of Both", "Cook There"],
        ),
    ] {
        let mut titles: Vec<_> = (told(&service, token).await.iter())
            .map(|item| item["title"].as_str().unwrap().to_owned())
            .collect();
        titles.sort();
        assert_eq!(titles, names);
    }
}

/// Somebody whose only right is one role with these lines, for the whole company.
async fn holding(owner: &PgPool, grantor: Uuid, name: &str, lines: &[&str]) -> Uuid {
    let (org, role) = (OrgId::one(), Uuid::new_v4());
    let account = cook(owner, name, None).await;
    let mut tx = owner.begin().await.unwrap();
    sqlx::query("UPDATE users SET roles = ARRAY['MEMBER'] WHERE id = $1")
        .bind(account)
        .execute(tx.as_mut())
        .await
        .unwrap();
    for sql in [
        "INSERT INTO access_roles (org_id, id, name_ko, status, version, created_by) \
         VALUES ($1, $2, $4, 'ACTIVE', 1, $3)",
        "INSERT INTO access_role_versions (org_id, role_id, version, name_ko, status, change_mode, created_by) \
         VALUES ($1, $2, 1, $4, 'ACTIVE', 'OPERATING', $3)",
    ] {
        sqlx::query(sql)
            .bind(org.as_uuid())
            .bind(role)
            .bind(grantor)
            .bind(name)
            .execute(tx.as_mut())
            .await
            .unwrap();
    }
    for domain in lines {
        sqlx::query(
            "INSERT INTO access_role_lines (org_id, role_id, version, domain, levels) \
             VALUES ($1, $2, 1, $3, ARRAY['view', 'edit'])",
        )
        .bind(org.as_uuid())
        .bind(role)
        .bind(domain)
        .execute(tx.as_mut())
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO access_grants (org_id, account_id, role_id, scope_kind, valid_from, effective_in_setup, \
                                    change_mode, reason_code, granted_by) \
         VALUES ($1, $2, $3, 'TENANT', now() - interval '400 days', true, 'OPERATING', 'NEW_HIRE', $4)",
    )
    .bind(org.as_uuid())
    .bind(account)
    .bind(role)
    .bind(grantor)
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    account
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn whoever_cannot_open_the_accounts_is_not_sent_there(owner: PgPool) {
    let (service, issuer) = router(&owner).await;
    let boss = admin(&owner, &passkey_service(), &issuer, "Office Lead").await;
    let account = cook(&owner, "Cook One", None).await;
    let used_up = code(&owner, account).await;
    for _ in 0..3 {
        wrong_date(&owner, &used_up).await;
    }
    for (name, lines, opens) in [
        ("Rights Alone", &["access"][..], StatusCode::FORBIDDEN),
        (
            "Rights And Records",
            &["access", "hr_basic"],
            StatusCode::OK,
        ),
    ] {
        let holder = holding(&owner, boss.id, name, lines).await;
        let token = session_token(&owner, &issuer, OrgId::one(), holder, "MEMBER").await;
        let (status, accounts) = read(&service, "/api/v1/directory/people", &token).await;
        assert_eq!(status, opens, "{name}: {accounts}");
        assert_eq!(
            told(&service, &token).await.len(),
            usize::from(opens == StatusCode::OK),
            "{name}"
        );
    }
}
