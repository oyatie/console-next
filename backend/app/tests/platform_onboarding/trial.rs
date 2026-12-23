// SPDX-License-Identifier: LicenseRef-Proprietary
//! A tenant the vendor opened, as the removal tests drive it.
use super::*;

pub(super) struct Trial {
    pub(super) service: axum::Router,
    pub(super) vendor: String,
    tenant: String,
    pub(super) org: Uuid,
    pub(super) admin: UserId,
}

impl Trial {
    /// A tenant the vendor opened over HTTP, with its first admin signed in.
    pub(super) async fn open(owner: &PgPool) -> Self {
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

    pub(super) async fn accept_terms(&self) {
        let path = "/api/v1/onboarding/terms";
        let terms = self.act("GET", path, Value::Null).await;
        let accepted = json!({"version": terms["version"], "sha256": terms["sha256"]});
        self.act("POST", path, accepted).await;
    }

    pub(super) async fn act(&self, method: &str, uri: &str, body: Value) -> Value {
        let (status, body) = send(&self.service, &self.tenant, method, uri, body).await;
        assert!(status.is_success(), "{method} {uri}: {status} {body}");
        body
    }

    /// What the vendor's list says about removing the tenant.
    pub(super) async fn listed(&self) -> Value {
        let list = "/api/platform/orgs";
        let (status, listed) = send(&self.service, &self.vendor, "GET", list, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{listed}");
        let mut rows = listed.as_array().unwrap().iter();
        let row = rows.find(|row| row["id"] == self.org.to_string()).unwrap();
        json!([row["removable"], row["removal_refusal"]])
    }

    pub(super) async fn remove(&self) -> (StatusCode, Value) {
        let uri = format!("/api/platform/orgs/{}", self.org);
        send(&self.service, &self.vendor, "DELETE", &uri, json!({})).await
    }

    /// The list says the tenant has data, the removal is refused and every row is still there.
    pub(super) async fn is_kept(&self, owner: &PgPool, why: &str) {
        let before = rows(owner, self.org).await;
        assert_eq!(
            self.listed().await,
            json!([false, "tenant_has_data"]),
            "{why}"
        );
        let (status, body) = self.remove().await;
        let refusal = (status, body["error"]["code"].as_str());
        assert_eq!(
            refusal,
            (StatusCode::CONFLICT, Some("tenant_has_data")),
            "{why}: {body}"
        );
        assert_eq!(rows(owner, self.org).await, before, "{why}");
    }
}

/// How many rows each table holds for the tenant.
pub(super) async fn rows(owner: &PgPool, org: Uuid) -> Vec<(String, i64)> {
    sqlx::query_as(
        "SELECT * FROM (
           SELECT c.table_name::text, (xpath('//n/text()', query_to_xml(
             format('SELECT count(*) AS n FROM %I WHERE org_id = %L', c.table_name, $1), false, true, '')))[1]::text::bigint AS n
           FROM information_schema.columns c JOIN information_schema.tables t USING (table_schema, table_name)
           WHERE c.table_schema = 'public' AND c.column_name = 'org_id' AND t.table_type = 'BASE TABLE') held
         WHERE n > 0 ORDER BY 1",
    )
    .bind(org)
    .fetch_all(owner)
    .await
    .unwrap()
}

pub(super) async fn send(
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
