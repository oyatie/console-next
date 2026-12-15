// SPDX-License-Identifier: LicenseRef-Proprietary
//! The one-click assign works on the whole tenant: a people grant over one legal entity is refused
//! with `scope_tenant_wide_only`, and a grant over the tenant is let through; its count is a read,
//! asked without an `Idempotency-Key`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[path = "support/http.rs"]
mod http;
use ::http::StatusCode;
use console_kernel_core::UserId;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

const ASSIGN: &str = "/api/v1/employment-assignments/assign-entity";

/// A people-edit grant for `user` over legal entity `entity`, or the whole tenant when `None`.
async fn people_grant(pool: &PgPool, org: Uuid, by: UserId, user: UserId, entity: Option<Uuid>) {
    let role: Uuid = sqlx::query_scalar("INSERT INTO access_roles (org_id,name_ko,status,version,created_by) VALUES ($1,gen_random_uuid()::text,'ACTIVE',1,$2) RETURNING id")
        .bind(org).bind(by.as_uuid()).fetch_one(pool).await.unwrap();
    sqlx::query("INSERT INTO access_role_versions (org_id,role_id,version,name_ko,status,change_mode,created_by) VALUES ($1,$2,1,'People','ACTIVE','SETUP',$3)")
        .bind(org).bind(role).bind(by.as_uuid()).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO access_role_lines (org_id,role_id,version,domain,levels) VALUES ($1,$2,1,'hr_basic',ARRAY['view','edit'])")
        .bind(org).bind(role).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO access_grants (org_id,account_id,role_id,scope_kind,legal_entity_id,valid_from,effective_in_setup,change_mode,reason_code,granted_by) \
         VALUES ($1,$2,$3,CASE WHEN $4::uuid IS NULL THEN 'TENANT' ELSE 'LEGAL_ENTITY' END,$4,now()-interval '1 day',true,'SETUP','TEST',$5)")
        .bind(org).bind(user.as_uuid()).bind(role).bind(entity).bind(by.as_uuid()).execute(pool).await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_grant_over_one_legal_entity_is_refused_and_a_tenant_grant_is_let_through(pool: PgPool) {
    let (org, ops) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let entity = Uuid::new_v4();
    sqlx::query("INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode) VALUES ($1,$2,true,'MIGRATION')")
        .bind(org).bind(entity).execute(&pool).await.unwrap();
    let scoped = http::add_user(&pool, org, &[]).await;
    people_grant(&pool, org, ops, scoped, Some(entity)).await;
    let wide = http::add_user(&pool, org, &[]).await;
    people_grant(&pool, org, ops, wide, None).await;

    let scoped = http::ctx(&pool, org, scoped, &[], None).await;
    // A read: the web client sends no Idempotency-Key on a GET.
    let (status, body) = scoped.send("GET", ASSIGN, None, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "scope_tenant_wide_only", "{body}");
    let (status, body) = scoped
        .call("POST", ASSIGN, Some(json!({ "legal_entity_id": entity })))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "scope_tenant_wide_only", "{body}");

    let wide = http::ctx(&pool, org, wide, &[], None).await;
    let (status, body) = wide.send("GET", ASSIGN, None, None).await;
    assert_eq!((status, &body), (StatusCode::OK, &json!({ "placed": 0 })));
}
