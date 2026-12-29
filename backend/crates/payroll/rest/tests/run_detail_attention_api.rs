// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
//! Cross-page server-side `attention_only` filtering proof for `GET /api/v1/payroll/runs/{id}`.
//! Verifies that `attention_only=true&limit=1&offset=0` surfaces an attention-requiring line
//! that sits on page 2+ of the unfiltered run (both exception-backed and missing-bank lines).

#[path = "fixtures/pay_view.rs"]
mod pay_view;

use axum::body::{Body, to_bytes};
use console_kernel_core::{OrgId, UserId};
use console_payroll_adapter_postgres::PgPayrollStore;
use console_payroll_rest::{PayrollRestState, router};
use console_platform_auth::{AccessTokenInput, JwtIssuer, JwtSettings, JwtVerifier};
use http::{Request, StatusCode, header};
use p256::ecdsa::SigningKey;
use p256::elliptic_curve::Generate;
use p256::pkcs8::{EncodePrivateKey, EncodePublicKey, LineEnding};
use serde_json::Value;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;
use uuid::Uuid;

const ISSUER: &str = "console-platform-auth";
const AUDIENCE: &str = "console-api";

async fn bearer(pool: &PgPool, signing: &SigningKey, user: UserId, org: OrgId) -> String {
    let private_pem = signing.to_pkcs8_pem(LineEnding::LF).unwrap();
    let public_pem = signing
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let issuer = JwtIssuer::from_es256_pem(
        JwtSettings {
            issuer: ISSUER.into(),
            audience: AUDIENCE.into(),
            access_token_ttl: Duration::minutes(15),
        },
        private_pem.as_bytes(),
        public_pem.as_bytes(),
    )
    .unwrap();
    console_platform_test_support::issue_session_token(
        pool,
        &issuer,
        AccessTokenInput {
            subject: user,
            org_id: org,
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

async fn get_json(app: &axum::Router, token: &str, uri: &str) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("GET")
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

/// A person with a salary account on file, as the run detail and the bank file read it.
async fn account_on_file(pool: &PgPool, org: OrgId, key: &str, by: UserId) -> Uuid {
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (birth_date, org_id, company, name, source_filename, source_sheet, source_row, source_key) \
         VALUES ('1990-01-01', $1, 'Acme', $2, 'seed.xlsx', 'S1', 1, $2) RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(key)
    .fetch_one(pool)
    .await
    .unwrap();
    console_platform_test_support::bank_account::seed_bank_account(
        pool,
        *org.as_uuid(),
        employee,
        *by.as_uuid(),
        true,
    )
    .await;
    employee
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn attention_only_surfaces_page_2_plus_lines_on_page_1(pool: PgPool) {
    let signing = SigningKey::generate();
    let public_pem = signing
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let verifier = JwtVerifier::from_es256_public_pem(
        JwtSettings {
            issuer: ISSUER.into(),
            audience: AUDIENCE.into(),
            access_token_ttl: Duration::minutes(15),
        },
        public_pem.as_bytes(),
    )
    .unwrap();

    let org = OrgId::one();
    console_platform_test_support::seed_org_and_super_admin(&pool, *org.as_uuid(), "att").await;
    let viewer =
        console_platform_test_support::seed_active_user(&pool, *org.as_uuid(), "EXECUTIVE", "view")
            .await;
    pay_view::grant_view(&pool, org, viewer, None).await;
    let token = bearer(&pool, &signing, viewer, org).await;

    let run_id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_draft_runs \
         (org_id, period_start, period_end, source_label, status, created_by) \
         VALUES ($1, DATE '2026-10-01', DATE '2026-10-31', 'Attention Filter Run', 'CALCULATED', $2) \
         RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(viewer.as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();

    for (key, name, bank_ok) in [
        ("alpha", "Alpha Clean", true),
        ("beta", "Beta Clean", true),
        ("delta", "Delta MissingBank", false),
    ] {
        let employee = if bank_ok {
            Some(account_on_file(&pool, org, key, viewer).await)
        } else {
            None
        };
        sqlx::query(
            "INSERT INTO payroll_draft_lines \
             (org_id, run_id, employee_id, employee_source_key, employee_display_name, employee_company, \
              gross_pay_source_present, net_pay_source_present, bank_account_registered, \
              nts_tax_row_status, calculation_status) \
             VALUES ($1, $2, $6, $3, $4, 'Acme', true, true, $5, 'VERIFIED_SOURCE_ROW', 'READY_FOR_REVIEW')",
        )
        .bind(org.as_uuid())
        .bind(run_id)
        .bind(key)
        .bind(name)
        .bind(bank_ok)
        .bind(employee)
        .execute(&pool)
        .await
        .unwrap();
    }

    // Line 3 alphabetically (`Gamma Exception`) has bank registered and READY_FOR_REVIEW,
    // but carries an OPEN payroll exception and sits on page 3 when limit=1.
    let gamma_line: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_draft_lines \
         (org_id, run_id, employee_id, employee_source_key, employee_display_name, employee_company, \
          gross_pay_source_present, net_pay_source_present, bank_account_registered, \
          nts_tax_row_status, calculation_status) \
         VALUES ($1, $2, $3, 'gamma', 'Gamma Exception', 'Acme', true, true, true, 'VERIFIED_SOURCE_ROW', 'READY_FOR_REVIEW') \
         RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(run_id)
    .bind(account_on_file(&pool, org, "gamma", viewer).await)
    .fetch_one(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO payroll_run_exceptions \
         (org_id, run_id, line_id, employee_display_name, kind, severity, summary_ko, status) \
         VALUES ($1, $2, $3, 'Gamma Exception', 'OVERTIME_ALLOWANCE', 'warn', 'Overtime allowance review required', 'OPEN')",
    )
    .bind(org.as_uuid())
    .bind(run_id)
    .bind(gamma_line)
    .execute(&pool)
    .await
    .unwrap();

    // Alpha's days that no run listed are listed now: the emptied question asks for nothing.
    sqlx::query(
        "INSERT INTO payroll_run_exceptions \
         (org_id, run_id, employee_id, employee_display_name, kind, severity, summary_ko, detail) \
         SELECT org_id, run_id, employee_id, employee_display_name, 'PRORATION', 'warn', 'days_not_listed', \
                '{\"unlisted_days\": []}' FROM payroll_draft_lines WHERE run_id = $1 AND employee_source_key = 'alpha'",
    )
    .bind(run_id)
    .execute(&pool)
    .await
    .unwrap();

    let rt = console_platform_test_support::runtime_role_pool(&pool).await;
    let app = router(PayrollRestState::new(
        PgPayrollStore::new(rt),
        Some(verifier),
    ));

    // Unfiltered page 1 with limit=1 returns Alpha Clean only (lines_total = 4).
    let (st, page1) = get_json(
        &app,
        &token,
        &format!("/api/v1/payroll/runs/{run_id}?limit=1&offset=0"),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{page1}");
    assert_eq!(page1["lines_total"], 4);
    assert_eq!(page1["lines"][0]["employee_display_name"], "Alpha Clean");

    // attention_only=true&limit=1&offset=0 surfaces Delta MissingBank (page 2+ unfiltered).
    let (st, att1) = get_json(
        &app,
        &token,
        &format!("/api/v1/payroll/runs/{run_id}?attention_only=true&limit=1&offset=0"),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{att1}");
    assert_eq!(att1["lines_total"], 2);
    assert_eq!(att1["lines"].as_array().unwrap().len(), 1);
    assert_eq!(
        att1["lines"][0]["employee_display_name"],
        "Delta MissingBank"
    );

    // attention_only=true&limit=1&offset=1 surfaces Gamma Exception (open exception on page 4 unfiltered).
    let (st, att2) = get_json(
        &app,
        &token,
        &format!("/api/v1/payroll/runs/{run_id}?attention_only=true&limit=1&offset=1"),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{att2}");
    assert_eq!(att2["lines_total"], 2);
    assert_eq!(att2["lines"].as_array().unwrap().len(), 1);
    assert_eq!(att2["lines"][0]["employee_display_name"], "Gamma Exception");
}
