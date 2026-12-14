// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Negative suite for department and workplace head appointments over HTTP. A reader
//! without the manage grant may not appoint or end a head: 403, the appointment rows and
//! the legacy head columns unchanged, the same request from a manager succeeding. Head
//! lists stop at the reader's reach (404, as the workplace and chart reads do) and keep the
//! note and its author from a reader who may not manage the record.

use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[path = "support/http.rs"]
mod support;
use support::{Ctx, add_user, ctx, structure, tenant};

#[path = "support/refusals.rs"]
mod refusals;
use refusals::refused;

const MANAGER: &[&str] = &["SUPER_ADMIN"];
/// Reads the org structure (`org_change_read`), holds neither `org_unit_manage` nor
/// `legal_entity_manage`.
const READER: &[&str] = &["ADMIN"];
const NOTE: &str = "Covering the reorganisation";

struct World {
    manager: Ctx,
    entity: String,
    workplace: String,
    dept: String,
    employee: Uuid,
}

async fn world(pool: &PgPool) -> World {
    let (org, user) = tenant(pool, MANAGER).await;
    let manager = ctx(pool, org, user, MANAGER, None).await;
    let (entity, workplace, ..) = structure(&manager).await;
    let (status, dept) = manager
        .call(
            "POST",
            "/api/v1/org-structure/units",
            Some(json!({ "kind": "DEPARTMENT", "name": "People Team", "workplace_id": workplace })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{dept}");
    let employee = sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, source_filename, source_sheet, source_row, source_key) \
         VALUES ($1, 'Ganada Inc.', 'Head Kim', 'roster.xlsx', 'Sheet1', 2, 'head-refusals') RETURNING id",
    )
    .bind(org)
    .fetch_one(pool)
    .await
    .unwrap();
    World {
        manager,
        entity,
        workplace,
        dept: dept["id"].as_str().unwrap().to_owned(),
        employee,
    }
}

fn appoint(employee: Uuid) -> Value {
    json!({ "employee_id": employee, "head_role": "PRIMARY", "note": NOTE })
}

/// Every appointment row and every legacy head column of the tenant.
async fn heads(pool: &PgPool, org: Uuid) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_array( \
           (SELECT COALESCE(jsonb_agg(to_jsonb(a) ORDER BY a.id), '[]') FROM org_unit_head_appointments a WHERE a.org_id = $1), \
           (SELECT COALESCE(jsonb_agg(jsonb_build_array(w.id, w.head_employee_id, w.head_since) ORDER BY w.id), '[]') \
              FROM workplaces w WHERE w.org_id = $1), \
           (SELECT COALESCE(jsonb_agg(jsonb_build_array(r.org_unit_id, r.version, r.attributes->'head_employee_id') \
                   ORDER BY r.org_unit_id, r.version), '[]') FROM org_unit_revisions r WHERE r.org_id = $1))",
    )
    .bind(org)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn reader(pool: &PgPool, w: &World, branches_of: &[&str]) -> Ctx {
    let user = add_user(pool, w.manager.org, READER).await;
    for workplace in branches_of {
        sqlx::query(
            "INSERT INTO user_branches (user_id, branch_id, org_id) \
             SELECT $1, default_branch_id, org_id FROM workplaces WHERE id = $2",
        )
        .bind(user.as_uuid())
        .bind(Uuid::parse_str(workplace).unwrap())
        .execute(pool)
        .await
        .unwrap();
    }
    ctx(pool, w.manager.org, user, READER, None).await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn head_writes_without_the_manage_grant_are_forbidden_and_write_nothing(pool: PgPool) {
    let w = world(&pool).await;
    let org = w.manager.org;
    let reader = reader(&pool, &w, &[&w.workplace]).await;
    let unit_heads = format!("/api/v1/org-units/{}/heads", w.dept);
    let workplace_heads = format!("/api/v1/workplaces/{}/heads", w.workplace);

    let before = heads(&pool, org).await;
    for uri in [&unit_heads, &workplace_heads] {
        let body = Some(appoint(w.employee));
        refused(
            &pool,
            &reader,
            "POST",
            uri,
            body,
            StatusCode::FORBIDDEN,
            "forbidden",
        )
        .await;
    }
    assert_eq!(
        heads(&pool, org).await,
        before,
        "a refused appointment wrote nothing"
    );

    // The same appointments from a manager succeed.
    let mut appointed = Vec::new();
    for uri in [&unit_heads, &workplace_heads] {
        let (status, record) = w.manager.call("POST", uri, Some(appoint(w.employee))).await;
        assert_eq!(status, StatusCode::CREATED, "{uri}: {record}");
        appointed.push(record["id"].as_str().unwrap().to_owned());
    }

    let before = heads(&pool, org).await;
    for id in &appointed {
        let uri = format!("/api/v1/org-heads/{id}/end");
        refused(
            &pool,
            &reader,
            "POST",
            &uri,
            Some(json!({})),
            StatusCode::FORBIDDEN,
            "forbidden",
        )
        .await;
    }
    assert_eq!(
        heads(&pool, org).await,
        before,
        "a refused end kept valid_to and the legacy head"
    );
    for id in &appointed {
        let uri = format!("/api/v1/org-heads/{id}/end");
        let (status, record) = w.manager.call("POST", &uri, Some(json!({}))).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {record}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn head_lists_stop_at_the_readers_reach_and_keep_the_note_from_readers(pool: PgPool) {
    let w = world(&pool).await;
    let registration: Uuid =
        sqlx::query_scalar("SELECT id FROM business_registrations WHERE legal_entity_id = $1")
            .bind(Uuid::parse_str(&w.entity).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    let (status, branch) = w
        .manager
        .call(
            "POST",
            &format!("/api/v1/legal-entities/{}/workplaces", w.entity),
            Some(json!({
                "name": "Busan Branch", "registration_id": registration, "same_address_as_registration": true,
                "opened_on": "2021-01-04", "is_head_office": false, "kind_code": "BRANCH",
                "insurance": { "shortcut": "ALL_ESTABLISHED_NUMBERS_LATER" },
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{branch}");
    let branch = branch["record"]["id"].as_str().unwrap().to_owned();
    let unit_heads = format!("/api/v1/org-units/{}/heads", w.dept);
    let workplace_heads = format!("/api/v1/workplaces/{}/heads", w.workplace);
    for uri in [&unit_heads, &workplace_heads] {
        let (status, record) = w.manager.call("POST", uri, Some(appoint(w.employee))).await;
        assert_eq!(status, StatusCode::CREATED, "{uri}: {record}");
    }

    // Reach over the branch only: the headquarters and its department are not found.
    let elsewhere = reader(&pool, &w, &[&branch]).await;
    for (uri, missing) in [
        (&workplace_heads, "workplace_not_found"),
        (&unit_heads, "org_unit_not_found"),
    ] {
        refused(
            &pool,
            &elsewhere,
            "GET",
            uri,
            None,
            StatusCode::NOT_FOUND,
            missing,
        )
        .await;
    }

    // Reach over the headquarters without the manage grant: the head, not the note or its author.
    let local = reader(&pool, &w, &[&w.workplace]).await;
    for uri in [&unit_heads, &workplace_heads] {
        let (status, list) = local.call("GET", uri, None).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {list}");
        let item = &list["items"][0];
        assert_eq!(item["employee_id"], json!(w.employee));
        assert_eq!(
            (&item["note"], &item["created_by"]),
            (&Value::Null, &Value::Null),
            "{uri}"
        );

        let (status, list) = w.manager.call("GET", uri, None).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {list}");
        assert_eq!(list["items"][0]["note"], json!(NOTE));
        assert_eq!(list["items"][0]["created_by"], json!(w.manager.user));
    }
}
