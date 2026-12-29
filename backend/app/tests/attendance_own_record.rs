// SPDX-License-Identifier: LicenseRef-Proprietary
#![cfg(feature = "attendance")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Whose days a clerk may record through the served router: everybody's but their own, and their own
//! too where nobody else who may record days works there.
#[allow(dead_code)]
#[path = "../../test-support/org_change_fixtures.rs"]
mod grants;
#[path = "support/http.rs"]
mod http;
#[path = "../../test-support/person_fixtures.rs"]
mod people;

use ::http::StatusCode;
use console_kernel_core::UserId;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const DAY: &str = "2026-12-01";

/// A department and the one below it, and a third beside them.
struct Units {
    division: Uuid,
    team: String,
    other: Uuid,
}

async fn unit(ctx: &http::Ctx, name: &str, under: Value) -> String {
    let mut body = json!({"kind": "DEPARTMENT", "name": name});
    body.as_object_mut()
        .unwrap()
        .extend(under.as_object().unwrap().clone());
    let path = "/api/v1/org-structure/units";
    let (status, made) = ctx.call("POST", path, Some(body)).await;
    assert!(status.is_success(), "{status} {made}");
    made["id"].as_str().unwrap().to_owned()
}

/// An administrator on the roster, placed in the team, and their employee record.
async fn clerk(pool: &PgPool) -> (http::Ctx, Uuid, Units) {
    let (org, user) = http::tenant(pool, &["SUPER_ADMIN"]).await;
    let ctx = http::ctx(pool, org, user, &["SUPER_ADMIN"], None).await;
    let (entity, workplace, branch, _) = http::structure(&ctx).await;
    let division = unit(&ctx, "Production", json!({"workplace_id": workplace})).await;
    let units = Units {
        division: division.parse().unwrap(),
        team: unit(&ctx, "Assembly", json!({"parent_org_unit_id": division})).await,
        other: unit(&ctx, "Sales", json!({"workplace_id": workplace}))
            .await
            .parse()
            .unwrap(),
    };
    let mut body = http::employee_body("E-101", &branch, &units.team);
    body["hire_date"] = json!("2026-01-02");
    let (status, hired) = ctx.call("POST", "/api/v1/employees", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{hired}");
    let employee: Uuid = hired["employee"]["id"].as_str().unwrap().parse().unwrap();
    let assignment = json!({"employee_id": employee, "legal_entity_id": entity,
        "workplace_id": workplace, "valid_from": "2026-01-02"});
    let path = "/api/v1/employment-assignments";
    let (status, bound) = ctx.call("POST", path, Some(assignment)).await;
    assert_eq!(status, StatusCode::CREATED, "{bound}");
    // rls-arming: ok the owner links the account to the hired person.
    sqlx::query("UPDATE users SET employee_id = $2 WHERE id = $1")
        .bind(user.as_uuid())
        .bind(employee)
        .execute(pool)
        .await
        .unwrap();
    people::bind_user_to_distinct_person(pool, user).await;
    (ctx, employee, units)
}

/// A colleague with these rights to attendance.
async fn colleague(pool: &PgPool, org: Uuid, levels: &[&str]) -> UserId {
    let user = http::add_user(pool, org, &[]).await;
    people::bind_user_to_distinct_person(pool, user).await;
    grants::grant_levels(pool, user, "attendance", levels).await;
    user
}

/// A colleague with these rights for the people of one department.
async fn leader(pool: &PgPool, org: Uuid, levels: &[&str], unit: Uuid) -> UserId {
    let user = colleague(pool, org, levels).await;
    // rls-arming: ok the owner narrows the grant to the department, which no user can do to a grant.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role=replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE access_grants SET scope_kind = 'DEPARTMENT', org_unit_id = $2 WHERE account_id = $1")
        .bind(user.as_uuid())
        .bind(unit)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    user
}

async fn leaves(pool: &PgPool, user: UserId) {
    // rls-arming: ok the owner says that this colleague no longer works there.
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(user.as_uuid())
        .execute(pool)
        .await
        .unwrap();
}

/// What the month says of the clerk's own row, and what saving a day of it answers.
async fn tries(clerk: &http::Ctx, employee: Uuid) -> (Value, StatusCode, Value) {
    let (status, month) = clerk
        .call("GET", "/api/v1/attendance/month?month=2026-12", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{month}");
    let rows = month["rows"].as_array().unwrap();
    let row = rows.iter().find(|r| r["employee_id"] == json!(employee));
    let row = row.unwrap();
    let day = json!({"cells": [{"employee_id": employee, "work_date": DAY, "value": "9-18"}],
        "source": "MANUAL", "evidence": {"kind": "PAPER_SHEET"}});
    let (status, answer) = clerk
        .call("POST", "/api/v1/attendance/entries", Some(day))
        .await;
    (json!([row["own"], row["own_alone"]]), status, answer)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_clerk_records_their_own_days_only_while_nobody_else_may(pool: PgPool) {
    const REVIEW: &str = "authz.own_record.break_glass";
    let (clerk, employee, _) = clerk(&pool).await;
    // Whoever only reads the days records none.
    colleague(&pool, clerk.org, &["view"]).await;
    let second = colleague(&pool, clerk.org, &["view", "edit"]).await;
    let (row, status, refused) = tries(&clerk, employee).await;
    assert_eq!(row, json!([true, null]));
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert!(refused.to_string().contains("own_row"), "{refused}");
    assert_eq!(http::audits(&pool, clerk.org, REVIEW).await, 0);

    leaves(&pool, second).await;
    let (row, status, saved) = tries(&clerk, employee).await;
    assert_eq!(row, json!([false, true]));
    assert!(status.is_success(), "{status} {saved}");
    assert_eq!(saved["saved"], 1, "{saved}");
    assert_eq!(http::audits(&pool, clerk.org, REVIEW).await, 1);
    // The month held nobody but the clerk, so each reading of it was one of their own days, alone or not.
    // rls-arming: ok the owner reads what the audit says.
    let own: Vec<bool> = sqlx::query_scalar(
        "SELECT (after_snap->>'self_read')::boolean FROM audit_events WHERE org_id = $1 AND action = 'attendance.month_read'",
    )
    .bind(clerk.org)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(own, [true, true]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_clerk_is_not_alone_while_a_leader_of_their_department_may_record_days(pool: PgPool) {
    let (clerk, employee, units) = clerk(&pool).await;
    let team: Uuid = units.team.parse().unwrap();
    for unit in [team, units.division] {
        let leader = leader(&pool, clerk.org, &["view", "edit"], unit).await;
        let (row, status, refused) = tries(&clerk, employee).await;
        assert_eq!(row, json!([true, null]), "{unit}");
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
        assert!(refused.to_string().contains("own_row"), "{refused}");
        leaves(&pool, leader).await;
    }
    // Deciding overtime is not recording days, and another department is not the clerk's.
    leader(&pool, clerk.org, &["view", "approve"], team).await;
    leader(&pool, clerk.org, &["view", "edit"], units.other).await;
    let (row, status, saved) = tries(&clerk, employee).await;
    assert_eq!(row, json!([false, true]));
    assert!(status.is_success(), "{status} {saved}");
}
