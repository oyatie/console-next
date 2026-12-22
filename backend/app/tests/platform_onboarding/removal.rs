// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use uuid::Uuid;

struct Trial {
    service: axum::Router,
    vendor: String,
    tenant: String,
    org: Uuid,
    admin: UserId,
}

impl Trial {
    /// A tenant the vendor opened over HTTP, with its first admin signed in.
    async fn open(owner: &PgPool) -> Self {
        let keys = gen_keys();
        let operator = UserId::new();
        seed_platform_admin(owner, operator).await;
        let runtime = console_rt_pool(owner).await;
        let service = build_router(app_state(runtime.clone(), &keys));
        let roles = || vec!["SUPER_ADMIN".to_owned()];
        let platform = OrgId::platform();
        let vendor = issue_token(&runtime, &keys, operator, platform, roles(), true).await;
        let body = json!({"slug": "trial", "name": "Trial"});
        let (status, made) = send(&service, &vendor, "POST", "/api/platform/orgs", body).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        let org: Uuid = made["org"]["id"].as_str().unwrap().parse().unwrap();
        let admin = UserId::from_uuid(made["admin_user_id"].as_str().unwrap().parse().unwrap());
        let tenant = OrgId::from_uuid(org);
        let tenant = issue_token(&runtime, &keys, admin, tenant, roles(), false).await;
        for module in ["notifications", "calendar"] {
            sqlx::query("INSERT INTO tenant_module_enrollments (org_id, module_key, enabled, change_ref) VALUES ($1, $2, true, $3)")
                .bind(org)
                .bind(module)
                .bind(Uuid::new_v4())
                .execute(owner)
                .await
                .unwrap();
        }
        Self {
            service,
            vendor,
            tenant,
            org,
            admin,
        }
    }

    async fn act(&self, method: &str, uri: &str, body: Value) -> Value {
        let (status, body) = send(&self.service, &self.tenant, method, uri, body).await;
        assert!(status.is_success(), "{method} {uri}: {status} {body}");
        body
    }

    async fn remove(&self) -> (StatusCode, Value) {
        let uri = format!("/api/platform/orgs/{}", self.org);
        let (status, listed) = send(
            &self.service,
            &self.vendor,
            "GET",
            "/api/platform/orgs",
            Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{listed}");
        let mine = listed.as_array().unwrap().iter();
        let row = mine
            .clone()
            .find(|row| row["id"] == self.org.to_string())
            .unwrap();
        assert_eq!(row["removable"], true, "{row}");
        send(&self.service, &self.vendor, "DELETE", &uri, json!({})).await
    }
}

async fn send(
    service: &axum::Router,
    token: &str,
    method: &str,
    uri: &str,
    body: Value,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header("Idempotency-Key", Uuid::new_v4().to_string())
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = service.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tenant_that_recorded_nothing_is_removed_after_its_admin_tried_the_product(
    owner: PgPool,
) {
    let trial = Trial::open(&owner).await;
    let request = Uuid::new_v4();
    let support = |id: Uuid, revision: i32, action: &str| {
        json!({"id": id, "request_id": request, "category": "SUPPORT", "expected_revision": revision,
               "action": action, "message": "How do I start?"})
    };
    trial
        .act(
            "POST",
            "/api/v1/tenant/platform-requests",
            support(request, 0, "OPEN"),
        )
        .await;
    let queue = format!("/api/platform/requests?org_id={}", trial.org);
    let reply = support(Uuid::new_v4(), 1, "REPLY");
    let (status, body) = send(&trial.service, &trial.vendor, "POST", &queue, reply).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let admin = trial.admin;
    let terms = trial
        .act("GET", "/api/v1/onboarding/terms", Value::Null)
        .await;
    let role = json!({"role_key": "trial_role", "display_name": "Trial",
        "permissions": [{"feature_key": "employee_directory_read", "permission_level": "allow"}]});
    for (method, uri, body) in [
        (
            "PUT",
            "/api/v1/me/notification-policies",
            json!({"scope": "category", "category": "platform.request.update"}),
        ),
        (
            "POST",
            "/api/v1/onboarding/terms",
            json!({"version": terms["version"], "sha256": terms["sha256"]}),
        ),
        (
            "PUT",
            "/api/v1/onboarding/steps/entity/owner",
            json!({"owner_user_id": admin.to_string()}),
        ),
        (
            "POST",
            "/api/v1/settings/auth.idle_timeout_minutes",
            json!({"value": 45, "expected_version": "code_default"}),
        ),
        (
            "POST",
            "/api/v1/reason-codes",
            json!({"domain": "approval_return", "label_ko": "Trial", "requires_note": false}),
        ),
        (
            "POST",
            "/api/v1/roster-fields",
            json!({"label": "Trial", "value_type": "TEXT", "section": "JOB"}),
        ),
        (
            "PUT",
            "/api/v1/employee-number-rules",
            json!({"scope_kind": "TENANT", "prefix": "A", "width": 4}),
        ),
        (
            "POST",
            "/api/v1/access/roles",
            json!({"name_ko": "Trial", "status": "ACTIVE", "lines": [{"domain": "org", "levels": ["view"]}]}),
        ),
        (
            "POST",
            "/api/v1/access/requests",
            json!({"screen": "people", "reason_code": "NEW_DUTY"}),
        ),
        ("POST", "/api/v1/access/reviews/2026-Q4/start", Value::Null),
        ("POST", "/api/v1/policy/roles", role),
        (
            "POST",
            "/api/v1/policy/drafts",
            json!({"draft_key": "trial.rule", "title": "Trial", "blocks": {
            "effect": "forbid", "action": "employee_directory_read", "resource_type": "employee", "conditions": []}}),
        ),
        ("PUT", "/api/v1/me/workspace", json!({"layout": {}})),
        (
            "PUT",
            "/api/v1/console/rollout/opt-in",
            json!({"opt_in": true}),
        ),
        (
            "PUT",
            "/api/v1/console/rollout/org-flag",
            json!({"enabled": true}),
        ),
        (
            "POST",
            "/api/v1/tenant/company-domain/request",
            json!({"slug": "trial-two"}),
        ),
    ] {
        trial.act(method, uri, body).await;
    }
    let (status, body) = trial.remove().await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM organizations WHERE id = $1")
        .bind(trial.org)
        .fetch_one(&owner)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

/// One record deletes with the organization and the other restricts it; both must stop a removal.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tenant_with_an_event_or_a_task_keeps_everything(owner: PgPool) {
    let trial = Trial::open(&owner).await;
    let event = json!({"scope_type": "TENANT", "title": "Kickoff",
        "starts_at": "2027-01-04T00:00:00Z", "ends_at": "2027-01-04T01:00:00Z"});
    let task = trial
        .act("POST", "/api/v1/me/todos", json!({"text": "Call"}))
        .await;
    let (status, body) = trial.remove().await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::CONFLICT, &json!("tenant_has_data")),
        "{body}"
    );
    trial
        .act(
            "DELETE",
            &format!("/api/v1/me/todos/{}", task["id"].as_str().unwrap()),
            Value::Null,
        )
        .await;
    trial
        .act("POST", "/api/v1/collaboration/calendar/events", event)
        .await;
    let (status, body) = trial.remove().await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::CONFLICT, &json!("tenant_has_data")),
        "{body}"
    );
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM collaboration_calendar_events WHERE org_id = $1")
            .bind(trial.org)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(kept, 1);
    trial.act("GET", "/api/v1/users", Value::Null).await;
}
