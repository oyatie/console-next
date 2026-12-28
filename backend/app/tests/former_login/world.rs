// SPDX-License-Identifier: LicenseRef-Proprietary
//! A company, somebody who has left it, and what they send from their phone.
use axum::Router;
use console_app::{AppConfig, AppRole, AppState, DatabaseDependency, build_router};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use super::seed::{self, SeededProfileFixture};
use super::support::{call_json, gen_keys, role_pool};

pub struct World {
    pub app: Router,
    pub owner: PgPool,
    pub public_pem: String,
    pub fx: SeededProfileFixture,
}

/// A linked employee with a passkey and a sign-in name, who held every right in the company and has left.
pub async fn left(owner: PgPool) -> World {
    let (private_pem, public_pem) = gen_keys();
    let fx = seed::seed_profile_fixture(&owner, &private_pem, &public_pem).await;
    let config = AppConfig::from_pairs([
        ("CONSOLE_APP_ROLE", AppRole::Api.to_string()),
        ("CONSOLE_HTTP_ADDR", "127.0.0.1:0".into()),
        ("CONSOLE_JWT_ISSUER", "console-platform-auth".into()),
        ("CONSOLE_JWT_AUDIENCE", "console-api".into()),
        ("CONSOLE_JWT_PUBLIC_KEY_PEM", public_pem.clone()),
        ("CONSOLE_JWT_PRIVATE_KEY_PEM", private_pem),
        ("CONSOLE_WEBAUTHN_RP_ID", "example.com".into()),
        (
            "CONSOLE_WEBAUTHN_RP_ORIGIN",
            "https://auth.example.com".into(),
        ),
    ])
    .unwrap();
    let runtime = role_pool(&owner, "console_rt").await;
    let app = build_router(AppState::new(config, DatabaseDependency::Postgres(runtime)).unwrap());
    let w = World {
        app,
        owner,
        public_pem,
        fx,
    };
    for sql in [
        "UPDATE employees SET employment_status = 'EXITED', exit_date = '2026-12-01', exit_on = '2026-12-01' \
          WHERE id = (SELECT employee_id FROM users WHERE id = $1)",
        "INSERT INTO user_sign_in_ids (org_id, user_id, login, effective_date, reason_code) \
         SELECT org_id, id, 'hong', CURRENT_DATE, 'SEED' FROM users WHERE id = $1",
        "UPDATE users SET roles = ARRAY['SUPER_ADMIN'], is_active = false, former_until = now() + interval '30 days' \
          WHERE id = $1",
    ] {
        w.on_account(sql).await;
    }
    w
}

impl World {
    pub async fn on_account(&self, sql: &'static str) {
        sqlx::query(sql)
            .bind(self.fx.user_a.as_uuid())
            .execute(&self.owner)
            .await
            .unwrap();
    }

    pub async fn call(
        &self,
        method: &str,
        uri: &str,
        token: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let key = Uuid::new_v4().to_string();
        let (status, _, body) = call_json(
            self.app.clone(),
            method,
            uri,
            Some(token),
            body,
            &[("Idempotency-Key", &key)],
        )
        .await;
        (status, body)
    }

    pub async fn challenge(&self, body: Value) -> Value {
        let path = "/api/v1/auth/passkey/login/start";
        let (status, _, start) =
            call_json(self.app.clone(), "POST", path, None, Some(body), &[]).await;
        assert_eq!(status, StatusCode::OK, "{start}");
        start
    }

    pub async fn sign_in(&mut self) -> (StatusCode, Value) {
        let start = self.challenge(json!({})).await;
        let mut challenge = start["challenge"].clone();
        challenge["publicKey"]["allowCredentials"] =
            json!([{ "type": "public-key", "id": self.fx.key.credential_id() }]);
        let credential = self.fx.key.assert(&challenge).unwrap();
        let body = json!({ "ceremony_id": start["ceremony_id"], "credential": credential });
        let path = "/api/v1/auth/passkey/login/finish";
        let (status, _, tokens) =
            call_json(self.app.clone(), "POST", path, None, Some(body), &[]).await;
        (status, tokens)
    }

    pub async fn signed_in(&mut self) -> (String, String) {
        let (status, tokens) = self.sign_in().await;
        assert_eq!(status, StatusCode::OK, "{tokens}");
        let part = |name: &str| tokens[name].as_str().unwrap().to_owned();
        (part("access_token"), part("refresh_token"))
    }

    pub async fn accept(&self, token: &str) {
        let path = "/api/v1/auth/privacy-consent/status";
        let (status, documents) = self.call("POST", path, token, Some(json!({}))).await;
        assert_eq!(status, StatusCode::OK, "{documents}");
        let body = json!({
            "privacy": documents["privacy"], "terms": documents["terms"],
            "privacy_collection": true, "terms_of_service": true,
        });
        let path = "/api/v1/auth/privacy-consent/accept";
        let (status, accepted) = self.call("POST", path, token, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{accepted}");
    }

    pub async fn document(&self, kind: &str) -> Uuid {
        // rls-arming: ok owner seeds one synthetic document of each kind
        sqlx::query_scalar(
            "INSERT INTO inbox_docs (org_id, recipient_user_id, kind, title, payload, source_kind, source_id) \
             VALUES ($1, $2, $3, $3, '{}', 'payroll_run', $3) RETURNING id",
        )
        .bind(self.fx.org_a.as_uuid())
        .bind(self.fx.user_a.as_uuid())
        .bind(kind)
        .fetch_one(&self.owner)
        .await
        .unwrap()
    }
}
