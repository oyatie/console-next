// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod settings_support;

use axum::body::{Body, to_bytes};
use console_app::build_router;
use console_kernel_core::{AuditAction, AuditEvent, BranchId, OrgId, TraceContext, UserId};
use console_platform_auth::{AccessTokenInput, JwtIssuer, JwtSettings};
use http::{Request, StatusCode, header};
use settings_support::{keys, released_app_state, runtime_pool, seed_legal_entity, seed_user};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;
use uuid::Uuid;

async fn setup_branch(pool: &PgPool, org: Uuid, name: &str) -> BranchId {
    let region: Uuid = sqlx::query_scalar(
        "INSERT INTO regions(id, name, org_id) VALUES(gen_random_uuid(), $1, $2) RETURNING id",
    )
    .bind(format!("reg-{name}-{}", Uuid::new_v4()))
    .bind(org)
    .fetch_one(pool)
    .await
    .unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO branches(id, region_id, name, org_id) VALUES(gen_random_uuid(), $1, $2, $3) RETURNING id",
    )
    .bind(region)
    .bind(name)
    .bind(org)
    .fetch_one(pool)
    .await
    .unwrap();
    BranchId::from_uuid(id)
}

async fn setup_workplace(pool: &PgPool, org: Uuid, entity: Uuid, branch: BranchId) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO workplaces (org_id, id, legal_entity_id, default_branch_id, needs_confirmation, created_change_mode)
         VALUES ($1, $2, $3, $4, true, 'MIGRATION')",
    )
    .bind(org)
    .bind(id)
    .bind(entity)
    .bind(*branch.as_uuid())
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn grant_domain_level(
    pool: &PgPool,
    org: Uuid,
    granter: UserId,
    grantee: UserId,
    (domain, level): (&str, &str),
    scope_kind: &str,
    workplace_id: Option<Uuid>,
) {
    let role_id = Uuid::new_v4();
    let role_name = format!("{domain}-{level}-{}", &role_id.simple().to_string()[..8]);
    sqlx::query(
        "INSERT INTO access_roles (org_id, id, name_ko, status, version, created_by)
         VALUES ($1, $2, $3, 'ACTIVE', 1, $4)",
    )
    .bind(org)
    .bind(role_id)
    .bind(&role_name)
    .bind(*granter.as_uuid())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO access_role_versions (org_id, role_id, version, name_ko, status, change_mode, created_by)
         VALUES ($1, $2, 1, $3, 'ACTIVE', 'SETUP', $4)",
    )
    .bind(org)
    .bind(role_id)
    .bind(&role_name)
    .bind(*granter.as_uuid())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO access_role_lines (org_id, role_id, version, domain, levels)
         VALUES ($1, $2, 1, $3, ARRAY[$4])",
    )
    .bind(org)
    .bind(role_id)
    .bind(domain)
    .bind(level)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO access_grants (
            org_id, id, account_id, role_id, scope_kind, workplace_id,
            valid_from, effective_in_setup, change_mode, reason_code, granted_by
         ) VALUES ($1, gen_random_uuid(), $2, $3, $4, $5, now() - interval '1 minute', true, 'SETUP', 'TEST', $6)",
    )
    .bind(org)
    .bind(*grantee.as_uuid())
    .bind(role_id)
    .bind(scope_kind)
    .bind(workplace_id)
    .bind(*granter.as_uuid())
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_audit(pool: &PgPool, org: Uuid, branch: BranchId, target_id: &str) {
    let event = AuditEvent::new(
        None,
        AuditAction::new("work_order.view").unwrap(),
        "work_order",
        target_id,
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    );
    sqlx::query(
        "INSERT INTO audit_events (id, actor, action, target_type, target_id, branch_id, trace_id, span_id, occurred_at, org_id)
         VALUES ($1, NULL, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(*event.id.as_uuid())
    .bind(event.action.as_str())
    .bind(event.target_type)
    .bind(event.target_id)
    .bind(*branch.as_uuid())
    .bind(event.trace.trace_id())
    .bind(event.trace.span_id())
    .bind(event.occurred_at)
    .bind(org)
    .execute(pool)
    .await
    .unwrap();
}

async fn member_token(
    pool: &PgPool,
    keys: &(String, String),
    org: Uuid,
    user: UserId,
    branches: Vec<BranchId>,
) -> String {
    let issuer = JwtIssuer::from_es256_pem(
        JwtSettings {
            issuer: "console-platform-auth".to_owned(),
            audience: "console-api".to_owned(),
            access_token_ttl: Duration::minutes(15),
        },
        keys.0.as_bytes(),
        keys.1.as_bytes(),
    )
    .unwrap();
    console_platform_test_support::issue_session_token(
        pool,
        &issuer,
        AccessTokenInput {
            subject: user,
            org_id: OrgId::from_uuid(org),
            roles: vec!["MEMBER".to_owned()],
            branches,
            platform: false,
            support: None,
            read_only: false,
            display_name: None,
            feature_grants: Vec::new(),
            authz_subject_version: 0,
            authz_policy_version: 0,
            session_generation: 0,
            issued_at: OffsetDateTime::now_utc(),
        },
        None,
        Vec::new(),
    )
    .await
}

async fn export_call(service: &axum::Router, token: &str) -> (StatusCode, String) {
    let response = service
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/audit/export?format=jsonl")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn audit_export_refuses_narrow_grant_without_writing_audit_row(pool: PgPool) {
    let org = Uuid::new_v4();
    sqlx::query("INSERT INTO organizations (id, slug, name) VALUES ($1, $2, 'Audit Export Scope')")
        .bind(org)
        .bind(org.to_string())
        .execute(&pool)
        .await
        .unwrap();

    let granter = seed_user(&pool, org, "SUPER_ADMIN").await;
    let entity = seed_legal_entity(&pool, org, granter).await;
    let branch_a = setup_branch(&pool, org, "BranchA").await;
    let branch_b = setup_branch(&pool, org, "BranchB").await;
    let wp_a = setup_workplace(&pool, org, entity, branch_a).await;

    insert_audit(&pool, org, branch_a, "evt-a").await;
    insert_audit(&pool, org, branch_b, "evt-b").await;

    let keys = keys();
    let service = build_router(
        released_app_state(runtime_pool(&pool).await, keys.1.clone(), &["audit-export"]).unwrap(),
    );

    // Narrow workplace audit:export paired with tenant-wide hr_basic:view must receive
    // 403 scope_tenant_wide_only and write zero audit.export rows.
    let narrow = seed_user(&pool, org, "MEMBER").await;
    grant_domain_level(
        &pool,
        org,
        granter,
        narrow,
        ("audit", "export"),
        "WORKPLACE",
        Some(wp_a),
    )
    .await;
    grant_domain_level(
        &pool,
        org,
        granter,
        narrow,
        ("hr_basic", "view"),
        "TENANT",
        None,
    )
    .await;
    let narrow_tok = member_token(&pool, &keys, org, narrow, vec![]).await;

    let (status, raw) = export_call(&service, &narrow_tok).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{raw}");
    let err: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(err["error"]["code"], "scope_tenant_wide_only", "{err}");

    let export_audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'audit.export'",
    )
    .bind(org)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        export_audits, 0,
        "refused narrow export must write no audit.export row"
    );

    // Tenant-wide audit:export succeeds and records one audit.export event.
    let wide = seed_user(&pool, org, "MEMBER").await;
    grant_domain_level(
        &pool,
        org,
        granter,
        wide,
        ("audit", "export"),
        "TENANT",
        None,
    )
    .await;
    let wide_tok = member_token(&pool, &keys, org, wide, vec![]).await;

    let (status, raw) = export_call(&service, &wide_tok).await;
    assert_eq!(status, StatusCode::OK, "{raw}");
    assert!(raw.contains("evt-a") && raw.contains("evt-b"), "{raw}");

    let export_audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'audit.export'",
    )
    .bind(org)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(export_audits, 1);
}
