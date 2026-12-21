// SPDX-License-Identifier: LicenseRef-Proprietary
//! A real payroll router on the `console_rt` pool with chosen release toggles,
//! for the endpoints that stay dark until a toggle releases them.
#![allow(dead_code)]

use axum::body::{Body, to_bytes};
use console_kernel_core::{OrgId, UserId};
use console_payroll_adapter_postgres::PgPayrollStore;
use console_payroll_rest::{PayrollRestState, router};
use console_platform_auth::{AccessTokenInput, JwtIssuer, JwtSettings, JwtVerifier};
use http::{Request, StatusCode, header};
use p256::ecdsa::SigningKey;
use p256::elliptic_curve::Generate;
use p256::pkcs8::{EncodePrivateKey, EncodePublicKey, LineEnding};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;
use uuid::Uuid;

fn settings() -> JwtSettings {
    JwtSettings {
        issuer: "console-platform-auth".into(),
        audience: "console-api".into(),
        access_token_ttl: Duration::minutes(15),
    }
}

pub struct Harness {
    pub pool: PgPool,
    pub org: OrgId,
    signing: SigningKey,
}

impl Harness {
    pub async fn new(pool: PgPool, slug: &str) -> Self {
        let org = OrgId::from_uuid(Uuid::new_v4());
        console_platform_test_support::seed_org_and_super_admin(&pool, *org.as_uuid(), slug).await;
        Self {
            pool,
            org,
            signing: SigningKey::generate(),
        }
    }

    pub async fn user(&self, name: &str) -> UserId {
        console_platform_test_support::seed_active_user(
            &self.pool,
            *self.org.as_uuid(),
            "EXECUTIVE",
            name,
        )
        .await
    }

    pub async fn app(&self, toggles: &[&str]) -> axum::Router {
        self.app_with_vault(toggles, None).await
    }

    /// The router with a vault that opens salary account numbers for the transfer file.
    pub async fn app_with_vault(
        &self,
        toggles: &[&str],
        vault: Option<std::sync::Arc<dyn console_hr_domain::import::rrn_value::RrnVault>>,
    ) -> axum::Router {
        let public = self
            .signing
            .verifying_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap();
        let verifier = JwtVerifier::from_es256_public_pem(settings(), public.as_bytes()).unwrap();
        let rt = console_platform_test_support::runtime_role_pool(&self.pool).await;
        router(
            PayrollRestState::new(PgPayrollStore::new(rt), Some(verifier))
                .with_release_toggles(toggles.iter().map(|t| (*t).to_owned()).collect())
                .with_account_vault(vault),
        )
    }

    pub async fn token(&self, user: UserId) -> String {
        let private = self.signing.to_pkcs8_pem(LineEnding::LF).unwrap();
        let public = self
            .signing
            .verifying_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap();
        let issuer =
            JwtIssuer::from_es256_pem(settings(), private.as_bytes(), public.as_bytes()).unwrap();
        console_platform_test_support::issue_session_token(
            &self.pool,
            &issuer,
            AccessTokenInput {
                subject: user,
                org_id: self.org,
                roles: vec!["EXECUTIVE".into()],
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
            },
            None,
            Vec::new(),
        )
        .await
    }

    /// A run in `status` with one uncalculated line for a fresh employee.
    // rls-arming: ok owner seeds the run, employee and line before requests use console_rt.
    pub async fn run_with_line(&self, status: &str, actor: UserId) -> (Uuid, Uuid) {
        // A run with a pay date belongs to a pay group: legacy runs carry neither.
        let pay_group: Uuid = sqlx::query_scalar(
            "WITH entity AS (INSERT INTO legal_entities (org_id, id, needs_confirmation, created_change_mode) \
                             VALUES ($1, gen_random_uuid(), true, 'MIGRATION') RETURNING id) \
             INSERT INTO pay_groups (org_id, id, legal_entity_id, name, pay_date_rule, base_period, \
                                     variable_period, proration, channel, sensitive, pay_basis_allowed) \
             SELECT $1, gen_random_uuid(), entity.id, 'Pay ' || substr(gen_random_uuid()::text, 1, 8), \
                    '{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}', \
                    '{\"start_day\":\"FIRST\",\"month_offset\":0}', '{\"start_day\":16,\"month_offset\":-1}', \
                    'CALENDAR_DAYS', 'ATTESTATION_ONLY', false, ARRAY['MONTHLY'] FROM entity RETURNING id",
        )
        .bind(self.org.as_uuid())
        .fetch_one(&self.pool)
        .await
        .unwrap();
        let run: Uuid = sqlx::query_scalar(
            "INSERT INTO payroll_draft_runs (org_id, pay_group_id, kind, attribution_month, pay_date, \
             period_start, period_end, variable_period_start, variable_period_end, source_label, status, created_by) \
             VALUES ($1, $2, 'REGULAR', DATE '2026-11-01', DATE '2026-12-10', DATE '2026-11-01', DATE '2026-11-30', \
                     DATE '2026-10-16', DATE '2026-11-15', 'Test payroll ' || $2::text, $3, $4) RETURNING id",
        )
        .bind(self.org.as_uuid())
        .bind(pay_group)
        .bind(status)
        .bind(actor.as_uuid())
        .fetch_one(&self.pool)
        .await
        .unwrap();
        let employee: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (org_id, company, name, employee_number, employment_status, \
             source_filename, source_sheet, source_row, source_key) \
             VALUES ($1, 'Synthetic Co.', 'Kim Synthetic', 'E-' || substr(gen_random_uuid()::text, 1, 8), \
                     'ACTIVE', 'seed.xlsx', 'S1', 1, gen_random_uuid()::text) RETURNING id",
        )
        .bind(self.org.as_uuid())
        .fetch_one(&self.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, \
             employee_display_name, employee_company, gross_pay_source_present, net_pay_source_present, \
             bank_account_registered, nts_tax_row_status, calculation_status) \
             VALUES ($1, $2, $3, 'e-1001', 'Kim Synthetic', 'Synthetic Co.', true, true, true, 'VERIFIED_SOURCE_ROW', 'READY_FOR_REVIEW')",
        )
        .bind(self.org.as_uuid())
        .bind(run)
        .bind(employee)
        .execute(&self.pool)
        .await
        .unwrap();
        (run, employee)
    }

    /// A salary account on file for `employee`, its envelope opaque bytes: the JSON preview
    /// reads only the bank and last four digits, and never opens it.
    // rls-arming: ok owner seeds the account before requests use console_rt.
    pub async fn account_on_file(&self, employee: Uuid, by: UserId, confirmed: bool) {
        sqlx::query(
            "INSERT INTO employee_bank_accounts (org_id, employee_id, bank_code, bank_name, account_last4,              holder_name, ciphertext, nonce, dek_wrapped, dek_nonce, key_version, alg_id, kek_id, msg_id,              commitment_tag, source, recorded_by, confirmed_by, confirmed_at)              VALUES ($1, $2, '088', 'Synthetic Bank', '6789', 'Kim Synthetic', decode(repeat('ab', 32), 'hex'),                      decode(repeat('01', 12), 'hex'), decode(repeat('02', 40), 'hex'), ''::bytea, 3,                      'aws-esdk-v2-aes256-gcm-hkdf-sha256-kwp', 'test-kek', decode(repeat('03', 32), 'hex'),                      decode(repeat('04', 32), 'hex'), 'HR', $3, CASE WHEN $4 THEN $3 END, CASE WHEN $4 THEN now() END)",
        )
        .bind(self.org.as_uuid())
        .bind(employee)
        .bind(by.as_uuid())
        .bind(confirmed)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    pub async fn audit_count(&self, action: &str) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = $2")
            .bind(self.org.as_uuid())
            .bind(action)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

pub async fn call(
    app: &axum::Router,
    token: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    let value =
        serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({ "raw_len": bytes.len() }));
    (status, value)
}
