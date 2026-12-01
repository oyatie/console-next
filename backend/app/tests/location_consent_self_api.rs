// SPDX-License-Identifier: LicenseRef-Proprietary
//! A person's own location consent needs no branch: consent is one record per person,
//! so an account whose scope covers several branches reads and changes it directly.
#![cfg(feature = "compliance")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[path = "support/http.rs"]
mod http;
use ::http::StatusCode;
use console_kernel_core::UserId;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const STATUS: &str = "/api/v1/location-consent/status";

async fn branch(pool: &PgPool, org: Uuid, name: &str) -> Uuid {
    sqlx::query_scalar("WITH r AS (INSERT INTO regions (org_id,name) VALUES ($1,$2) RETURNING id) INSERT INTO branches (org_id,region_id,name) SELECT $1,id,$2 FROM r RETURNING id")
        .bind(org).bind(name).fetch_one(pool).await.unwrap()
}

/// An ADMIN account whose scope is these branches, linked to an active employee at `home` when given.
async fn account(pool: &PgPool, org: Uuid, branches: &[Uuid], home: Option<Uuid>) -> http::Ctx {
    let user: UserId = http::add_user(pool, org, &["ADMIN"]).await;
    for &branch in branches {
        sqlx::query("INSERT INTO user_branches (user_id,branch_id,org_id) VALUES ($1,$2,$3)")
            .bind(user.as_uuid())
            .bind(branch)
            .bind(org)
            .execute(pool)
            .await
            .unwrap();
    }
    if let Some(home) = home {
        let employee = Uuid::new_v4();
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(tx.as_mut())
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO employees (id, org_id, company, name, employee_number, employment_status, home_branch_id, \
             source_filename, source_sheet, source_row, source_key, raw_row, source_metadata) \
             VALUES ($1, $2, 'Consent Co', 'Kim', $1::text, 'ACTIVE', $3, 'roster.xlsx', 'Sheet1', 2, $4, '{}', '{}')",
        )
        .bind(employee).bind(org).bind(home).bind(format!("roster:{employee}"))
        .execute(tx.as_mut()).await.unwrap();
        sqlx::query("UPDATE users SET employee_id=$1 WHERE id=$2")
            .bind(employee)
            .bind(user.as_uuid())
            .execute(tx.as_mut())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    http::ctx(pool, org, user, &["ADMIN"], None).await
}

async fn transition(ctx: &http::Ctx, action: &str, body: Value) -> (StatusCode, Value) {
    ctx.call(
        "POST",
        &format!("/api/v1/location-consent/{action}"),
        Some(body),
    )
    .await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_account_without_a_workplace_reads_its_consent_and_is_told_why_it_cannot_grant(
    pool: PgPool,
) {
    let (org, owner) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let branches = [branch(&pool, org, "A").await, branch(&pool, org, "B").await];
    let wide = http::ctx(&pool, org, owner, &["SUPER_ADMIN"], None).await;
    let several = account(&pool, org, &branches, None).await;
    for ctx in [&wide, &several] {
        let (status, body) = ctx.call("GET", STATUS, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["state"], "NO_RECORD");
        assert_eq!(body["may_collect"], false);
        assert!(body.get("branch_id").is_none(), "{body}");
        let (status, body) = transition(ctx, "grant", json!({})).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["error"]["code"], "location_consent_workplace_required");
    }
    // A named branch in scope still records the consent; after that the record answers without one.
    let (status, body) = transition(&several, "grant", json!({ "branch_id": branches[0] })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = several.call("GET", STATUS, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        (body["state"].clone(), body["branch_id"].clone()),
        (json!("GRANTED"), json!(branches[0]))
    );
    let (status, body) = transition(&several, "withdraw", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        (body["state"].clone(), body["branch_id"].clone()),
        (json!("WITHDRAWN"), json!(branches[0]))
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_linked_employee_over_several_branches_consents_at_the_home_branch(pool: PgPool) {
    let (org, _) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let branches = [branch(&pool, org, "A").await, branch(&pool, org, "B").await];
    let ctx = account(&pool, org, &branches, Some(branches[1])).await;
    let (status, body) = ctx.call("GET", STATUS, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        (body["state"].clone(), body["branch_id"].clone()),
        (json!("NO_RECORD"), json!(branches[1]))
    );
    for (action, state) in [
        ("grant", "GRANTED"),
        ("suspend", "SUSPENDED"),
        ("resume", "GRANTED"),
        ("withdraw", "WITHDRAWN"),
    ] {
        let (status, body) = transition(&ctx, action, json!({})).await;
        assert_eq!(status, StatusCode::OK, "{action}: {body}");
        assert_eq!(
            (body["state"].clone(), body["branch_id"].clone()),
            (json!(state), json!(branches[1]))
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_former_employee_or_a_closed_home_workplace_gives_no_workplace(pool: PgPool) {
    let (org, _) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let branches = [branch(&pool, org, "A").await, branch(&pool, org, "B").await];
    let left = account(&pool, org, &branches, Some(branches[1])).await;
    let closed_home = branch(&pool, org, "C").await;
    let closed = account(&pool, org, &branches, Some(closed_home)).await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET employment_status = 'EXITED' WHERE id = (SELECT employee_id FROM users WHERE id = $1)")
        .bind(left.user.as_uuid())
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE branches SET deactivated_at = now() WHERE id = $1")
        .bind(closed_home)
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for ctx in [&left, &closed] {
        let (status, body) = ctx.call("GET", STATUS, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(body.get("branch_id").is_none(), "{body}");
        let (status, body) = transition(ctx, "grant", json!({})).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["error"]["code"], "location_consent_workplace_required");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_unlinked_account_with_one_branch_consents_there(pool: PgPool) {
    let (org, _) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let only = branch(&pool, org, "A").await;
    let ctx = account(&pool, org, &[only], None).await;
    let (status, body) = ctx.call("GET", STATUS, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        (body["state"].clone(), body["branch_id"].clone()),
        (json!("NO_RECORD"), json!(only))
    );
    let (status, body) = transition(&ctx, "grant", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        (body["state"].clone(), body["branch_id"].clone()),
        (json!("GRANTED"), json!(only))
    );
}
