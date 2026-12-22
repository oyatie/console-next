// SPDX-License-Identifier: LicenseRef-Proprietary
use http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::app_router;
use super::seed::seed_profile_fixture;
use super::support::{call_json, gen_keys, role_pool};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn screen6_change_requests_attestations_certificates_and_address_search(pool: PgPool) {
    let (priv_pem, pub_pem) = gen_keys();
    let fx = seed_profile_fixture(&pool, &priv_pem, &pub_pem).await;
    let app = app_router(role_pool(&pool, "console_rt").await, priv_pem, pub_pem);

    // 1. A change request's payload is kept in clear, so it never takes an account number: a
    // number goes only into the sealed store, through the profile write, which without a fresh
    // passkey bound to the person refuses it without echoing it and stores nothing.
    let (st, _, refused) = call_json(
        app.clone(),
        "PATCH",
        "/api/v1/me/profile",
        Some(&fx.tok_a),
        Some(
            json!({"bank_account": {"bank_code": "088", "bank_name": "Synthetic Bank",
                                      "account_number": "110-987-654321", "holder_name": "Kim"}}),
        ),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED, "{refused}");
    assert_eq!(refused["error"]["code"], "step_up_required", "{refused}");
    assert!(!refused.to_string().contains("654321"), "{refused}");
    // The flag is not filed on its own any more: the sealed account is the one record of an
    // account on file, and the flag follows it. A request for it is refused, with or without a
    // number, and the flag stays as it was.
    for body in [
        json!({"field": "bank_account_registered", "bank_account_registered": true, "account_number": "123"}),
        json!({"field": "bank_account_registered", "bank_account_registered": true}),
    ] {
        let (st, _, refused) = call_json(
            app.clone(),
            "POST",
            "/api/v1/me/profile/change-requests",
            Some(&fx.tok_a),
            Some(body),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    }
    let (_, _, refused) = call_json(
        app.clone(),
        "POST",
        "/api/v1/me/profile/change-requests",
        Some(&fx.tok_a),
        Some(json!({"field": "bank_account_registered", "bank_account_registered": true})),
        &[],
    )
    .await;
    assert_eq!(
        refused["error"]["code"], "bank_account_registered_retired",
        "{refused}"
    );
    let (_, _, prof2) = call_json(
        app.clone(),
        "GET",
        "/api/v1/me/profile",
        Some(&fx.tok_a),
        None,
        &[],
    )
    .await;
    assert_eq!(prof2["bank_account_registered"], false);
    let filed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM employee_bank_account_attestations WHERE org_id = $1 AND employee_id = $2",
    )
    .bind(fx.org_a.as_uuid())
    .bind(fx.emp_a)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(filed, 0);
    // One filed before this release can still be declined, and approving it is refused clearly.
    let legacy = async || {
        // rls-arming: ok owner files a request the way the previous release did.
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO change_requests (org_id, kind, subject_type, subject_id, payload, reason_code, \
               requested_by, assignee_role) \
             VALUES ($1, 'PROFILE_CORRECTION', 'EMPLOYEE', $2, \
                     '{\"changes\": {\"bank_account_registered\": true}}', 'SELF_SERVICE', $3, 'HR') \
             RETURNING id",
        )
        .bind(fx.org_a.as_uuid())
        .bind(fx.emp_a)
        .bind(fx.user_a.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let decide = |id: Uuid, decision: &'static str| {
        let app = app.clone();
        let tok = fx.tok_admin.clone();
        async move {
            let body = json!({"decision": decision, "reason_code": "USER_REQUEST"});
            let path = format!("/api/v1/change-requests/{id}/decide");
            call_json(app, "POST", &path, Some(&tok), Some(body), &[]).await
        }
    };
    let open = legacy().await;
    let (st, _, refused) = decide(open, "APPLY").await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(
        refused["error"]["code"], "bank_account_registered_retired",
        "{refused}"
    );
    let (st, _, declined) = decide(open, "DECLINE").await;
    assert_eq!(st, StatusCode::OK, "{declined}");

    // 2. Self-service certificates + tenant isolation.
    assert_eq!(
        call_json(
            app.clone(),
            "PUT",
            "/api/v1/hr/certificate-settings",
            Some(&fx.tok_admin),
            Some(json!({"legal_entity_id": fx.entity_a, "prefix": "CERT", "width": 6, "seal_text": "CEO Seal", "expected_version": 0})),
            &[],
        )
        .await
        .0,
        StatusCode::OK
    );
    let (st, _, cert) = call_json(
        app.clone(),
        "POST",
        "/api/v1/me/certificates",
        Some(&fx.tok_a),
        Some(json!({"kind": "EMPLOYMENT", "items": ["period", "position"], "purpose": "Bank submit"})),
        &[("Idempotency-Key", &Uuid::new_v4().to_string())],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{cert}");
    let cert_id = cert["id"].as_str().unwrap();
    assert_eq!(
        call_json(
            app.clone(),
            "GET",
            &format!("/api/v1/me/certificates/{cert_id}"),
            Some(&fx.tok_a),
            None,
            &[],
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call_json(
            app.clone(),
            "GET",
            &format!("/api/v1/me/certificates/{cert_id}"),
            Some(&fx.tok_b),
            None,
            &[],
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call_json(
            app.clone(),
            "GET",
            "/api/v1/me/certificates",
            Some(&fx.tok_unlinked),
            None,
            &[],
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // 3. Tenant-authenticated address reference search (?q=...).
    assert_eq!(
        call_json(
            app.clone(),
            "GET",
            "/api/v1/ref/address-search?q=Teheran",
            Some(&fx.tok_a),
            None,
            &[],
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call_json(
            app,
            "GET",
            "/api/v1/ref/address-search?q=test",
            None,
            None,
            &[],
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
}
