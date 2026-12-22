// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! What the mute-policy endpoint refuses, over the real router.
use axum::body::{Body, to_bytes};
use console_kernel_core::{OrgId, TraceContext};
use console_notifications_adapter_postgres::PgNotificationStore;
use console_notifications_application::EmitNotificationCommand;
use console_notifications_domain::NotificationLink;
use console_notifications_rest::{NotificationRestState, router};
use console_platform_auth::{AccessTokenInput, JwtIssuer, JwtSettings, JwtVerifier};
use console_platform_test_support::{issue_session_token, runtime_role_pool, seed_active_user};
use http::{Request, StatusCode, header};
use p256::ecdsa::SigningKey;
use p256::elliptic_curve::Generate;
use p256::pkcs8::{EncodePrivateKey, EncodePublicKey, LineEnding};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;

/// A security notice cannot be muted by its category or its source: 422 with a stable code and
/// nothing written. The list says which notices can be, so no screen has to keep its own rule.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_mute_that_would_hide_a_security_notice_is_refused(pool: PgPool) {
    console_platform_request_context::scope_org(OrgId::one(), async move {
        let signing_key = SigningKey::generate();
        let private_pem = signing_key.to_pkcs8_pem(LineEnding::LF).unwrap();
        let public_pem = signing_key
            .verifying_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap();
        let settings = JwtSettings {
            issuer: "console-platform-auth".to_owned(),
            audience: "console-api".to_owned(),
            access_token_ttl: Duration::minutes(15),
        };
        let user = seed_active_user(&pool, *OrgId::one().as_uuid(), "ADMIN", "reader").await;
        sqlx::query("INSERT INTO tenant_module_enrollments (org_id, module_key, enabled, change_ref) VALUES ($1, 'notifications', true, 'test-notifications') ON CONFLICT DO NOTHING")
            .bind(OrgId::one().as_uuid())
            .execute(&pool)
            .await
            .unwrap();
        let store = PgNotificationStore::new(pool.clone());
        for (category, screen) in [
            ("tenant.ops_recovery", "account"),
            ("platform.request.update", "platform-requests"),
        ] {
            let notice = EmitNotificationCommand {
                actor: None,
                recipient: user,
                category: category.to_owned(),
                kind: "info".to_owned(),
                text: "Notice".to_owned(),
                link: NotificationLink::Screen {
                    screen: screen.to_owned(),
                },
                dedup_key: None,
                trace: TraceContext::generate(),
                occurred_at: OffsetDateTime::now_utc(),
            };
            store.emit_notification(notice).await.unwrap();
        }
        let verifier =
            JwtVerifier::from_es256_public_pem(settings.clone(), public_pem.as_bytes()).unwrap();
        let service = router(NotificationRestState::new(
            PgNotificationStore::new(runtime_role_pool(&pool).await),
            Some(verifier),
        ));
        let issuer =
            JwtIssuer::from_es256_pem(settings, private_pem.as_bytes(), public_pem.as_bytes())
                .unwrap();
        let input = AccessTokenInput {
            subject: user,
            org_id: OrgId::one(),
            roles: vec!["ADMIN".to_owned()],
            branches: Vec::new(),
            platform: false,
            support: None,
            read_only: false,
            display_name: None,
            feature_grants: Vec::new(),
            authz_subject_version: 0,
            authz_policy_version: 0,
            session_generation: 0,
            issued_at: OffsetDateTime::now_utc(),
        };
        let token = issue_session_token(&pool, &issuer, input, None, Vec::new()).await;
        let policies = "/api/v1/me/notification-policies";

        for refused in [
            json!({ "scope": "category", "category": "tenant.ops_recovery" }),
            json!({ "scope": "category", "category": "added.later" }),
            json!({ "scope": "object", "link": { "type": "screen", "screen": "account" } }),
            json!({ "scope": "object", "link": { "type": "object", "kind": "employee", "id": "1" } }),
        ] {
            let answer = send(&service, "PUT", policies, &token, &refused).await;
            assert_eq!(answer.0, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
            assert_eq!(
                answer.1["error"]["code"], "notifications.refuse.security_notice",
                "{refused}"
            );
        }
        let written: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM notification_policies) \
                  + (SELECT count(*) FROM audit_events WHERE action = 'notification.policy_set')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(written, 0, "a refused mute writes nothing");

        let listed = send(&service, "GET", "/api/v1/me/notifications", &token, &Value::Null).await;
        let rows = listed.1["items"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        for row in rows {
            let ordinary = row["category"] == "platform.request.update";
            assert_eq!(row["can_mute"], ordinary, "{row}");
        }
        for accepted in [
            json!({ "scope": "category", "category": "platform.request.update" }),
            json!({ "scope": "object", "link": { "type": "screen", "screen": "platform-requests" } }),
            json!({ "scope": "all" }),
        ] {
            let answer = send(&service, "PUT", policies, &token, &accepted).await;
            assert_eq!(answer.0, StatusCode::OK, "{accepted}");
        }
        let unread = "/api/v1/me/notifications/unread-count";
        let count = send(&service, "GET", unread, &token, &Value::Null).await;
        assert_eq!(count.1["unread"], 1, "only the security notice still asks for attention");
    })
    .await;
}

async fn send(
    service: &axum::Router,
    method: &str,
    uri: &str,
    token: &str,
    body: &Value,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = service.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}
