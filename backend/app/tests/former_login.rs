// SPDX-License-Identifier: LicenseRef-Proprietary
//! Somebody who has left signs in for their own pay slips and certificates, for the time the company sets, and reaches
//! nothing else: every documented operation is asked, and a new one is closed until somebody puts it on the list.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, dead_code)]

#[path = "authz_middleware_invariant/openapi_ops.rs"]
mod openapi_ops;
#[path = "support/self_service_profile_seed.rs"]
mod seed;
#[path = "support/self_service_harness.rs"]
mod support;
#[path = "former_login/world.rs"]
mod world;

use console_platform_auth::{JwtSettings, JwtVerifier, lock_account_tx};
use console_platform_request_context::former::former_login_routes;
use console_platform_test_support::soft_passkey::passkey_service;
use http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use support::call_json;
use world::left;

const LIMITED: &str = "former_login_limited";
const DOCS: &str = "/api/v1/me/inbox-docs";
const CERTIFICATES: &str = "/api/v1/me/certificates";
const REFRESH: &str = "/api/v1/auth/token/refresh";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn somebody_who_left_signs_in_for_their_own_papers(owner: PgPool) {
    let mut w = left(owner).await;
    let slug: String = sqlx::query_scalar("SELECT slug FROM organizations WHERE id = $1")
        .bind(w.fx.org_a.as_uuid())
        .fetch_one(&w.owner)
        .await
        .unwrap();
    let named = w
        .challenge(json!({ "identifier": format!("e-001@{slug}") }))
        .await;
    assert_eq!(
        named["challenge"]["publicKey"]["allowCredentials"][0]["id"],
        w.fx.key.credential_id(),
        "the sign-in name still finds the passkey"
    );

    let (token, refresh) = w.signed_in().await;
    let verifier = JwtVerifier::from_es256_public_pem(
        JwtSettings {
            issuer: "console-platform-auth".into(),
            audience: "console-api".into(),
            access_token_ttl: time::Duration::minutes(15),
        },
        w.public_pem.as_bytes(),
    )
    .unwrap();
    let claims = verifier.verify_access_token(&token).unwrap();
    assert!(claims.former_until.is_some());
    assert!(claims.roles.is_empty() && claims.feature_grants.is_empty());

    // The consent comes first, on the listed calls and on all others.
    for path in [DOCS, "/api/v1/users/me"] {
        let (status, body) = w.call("GET", path, &token, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
        assert_eq!(body["error"]["code"], "privacy_consent_required", "{path}");
    }
    w.accept(&token).await;

    let (payslip, notice) = (
        w.document("payslip").await,
        w.document("legal_notice").await,
    );
    let (status, listed) = w.call("GET", DOCS, &token, None).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let kinds: Vec<_> = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|doc| doc["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["payslip"], "the notices of the company stay there");
    for (id, expected) in [(payslip, StatusCode::OK), (notice, StatusCode::NOT_FOUND)] {
        let (status, body) = w.call("GET", &format!("{DOCS}/{id}"), &token, None).await;
        assert_eq!(status, expected, "{body}");
    }

    // rls-arming: ok owner seeds the numbering and seal of the company
    sqlx::query(
        "INSERT INTO hr_certificate_entity_settings (org_id, legal_entity_id, prefix, width, seal_text, updated_by) \
         SELECT org_id, id, 'HR', 6, 'TestCorp', $2 FROM legal_entities WHERE org_id = $1",
    )
    .bind(w.fx.org_a.as_uuid())
    .bind(w.fx.user_a.as_uuid())
    .execute(&w.owner)
    .await
    .unwrap();
    let certificate = json!({ "kind": "EXIT", "items": ["period"], "purpose": "Bank submit" });
    let (status, issued) = w
        .call("POST", CERTIFICATES, &token, Some(certificate))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    let (status, mine) = w.call("GET", CERTIFICATES, &token, None).await;
    assert_eq!(status, StatusCode::OK, "{mine}");
    assert_eq!(mine["items"][0]["id"], issued["id"]);
    let one = format!("{CERTIFICATES}/{}", issued["id"].as_str().unwrap());
    assert_eq!(w.call("GET", &one, &token, None).await.0, StatusCode::OK);

    // The session renews itself and stays what it was.
    let body = json!({ "refresh_token": refresh });
    let (status, _, renewed) =
        call_json(w.app.clone(), "POST", REFRESH, None, Some(body), &[]).await;
    assert_eq!(status, StatusCode::OK, "{renewed}");
    let renewed = verifier
        .verify_access_token(renewed["access_token"].as_str().unwrap())
        .unwrap();
    assert_eq!(renewed.former_until, claims.former_until);
}

/// The whole contract, asked with the token of somebody who left. What is not on the list answers with one refusal.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn every_call_off_the_list_is_closed(owner: PgPool) {
    let mut w = left(owner).await;
    let (token, _) = w.signed_in().await;
    w.accept(&token).await;

    let mut listed: Vec<_> = former_login_routes()
        .map(|(method, path)| (method.clone(), (*path).to_owned()))
        // Asked in the other test; here it would end this session.
        .filter(|(_, path)| !path.ends_with("/auth/logout"))
        .collect();
    let mut open = Vec::new();
    for op in openapi_ops::openapi_operations() {
        if op.path.ends_with("/auth/logout") {
            continue;
        }
        let path = openapi_ops::materialize_path(&op.path);
        let body = (op.method != http::Method::GET).then(|| json!({}));
        let (status, answer) = w.call(op.method.as_str(), &path, &token, body).await;
        let closed = status == StatusCode::FORBIDDEN && answer["error"]["code"] == LIMITED;
        match listed
            .iter()
            .position(|(method, path)| *method == op.method && *path == op.path)
        {
            Some(found) => {
                assert!(!closed, "{} {} is listed but closed", op.method, op.path);
                listed.swap_remove(found);
            }
            None if !closed => open.push(format!("{} {} {status}", op.method, op.path)),
            None => {}
        }
    }
    assert_eq!(open, Vec::<String>::new(), "open to somebody who has left");
    assert!(listed.is_empty(), "listed, but no such call: {listed:?}");

    for path in ["/api/v1/not-written-yet", "/api/v2/me/leave"] {
        let (status, answer) = w.call("GET", path, &token, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
        assert_eq!(answer["error"]["code"], LIMITED, "{path}");
    }
}

/// Over, ended early by the company, or opened again as an ordinary login: the old session is dead each time.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_session_ends_with_the_time_and_with_a_new_job(owner: PgPool) {
    let mut w = left(owner).await;
    for (end, again) in [
        (
            "UPDATE users SET former_until = now() - interval '1 second' WHERE id = $1",
            StatusCode::UNAUTHORIZED,
        ),
        (
            "UPDATE users SET former_until = NULL WHERE id = $1",
            StatusCode::UNAUTHORIZED,
        ),
        (
            "UPDATE users SET is_active = true WHERE id = $1",
            StatusCode::OK,
        ),
    ] {
        w.on_account("UPDATE users SET is_active = false, former_until = now() + interval '30 days' WHERE id = $1").await;
        let (token, refresh) = w.signed_in().await;
        w.accept(&token).await;
        assert_eq!(w.call("GET", DOCS, &token, None).await.0, StatusCode::OK);

        w.on_account(end).await;
        assert_eq!(
            w.call("GET", DOCS, &token, None).await.0,
            StatusCode::UNAUTHORIZED,
            "{end}"
        );
        let body = json!({ "refresh_token": refresh });
        let (status, _, _) = call_json(w.app.clone(), "POST", REFRESH, None, Some(body), &[]).await;
        assert_eq!(status, again, "{end}");
        assert_eq!(w.sign_in().await.0, again, "{end}");
    }
    let left_over: bool =
        sqlx::query_scalar("SELECT former_until IS NOT NULL FROM users WHERE id = $1")
            .bind(w.fx.user_a.as_uuid())
            .fetch_one(&w.owner)
            .await
            .unwrap();
    assert!(!left_over, "an ordinary login has no end for own papers");
}

/// A release that does not know the time for own papers asks `is_active` at its three doors (the signed proof, the
/// renewal, every request), and so does everything here that is not the sign-in page. Going back leaves nobody in.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_previous_release_lets_nobody_in(owner: PgPool) {
    let mut w = left(owner).await;
    w.signed_in().await;
    let proof = w.fx.key.step_up(&w.owner).await;
    let refused = passkey_service()
        .finish_authentication(
            &w.owner,
            proof["ceremony_id"].as_str().unwrap().parse().unwrap(),
            serde_json::from_value(proof["credential"].clone()).unwrap(),
        )
        .await;
    assert!(refused.is_err(), "the proof the previous release verifies");
    let mut tx = w.owner.begin().await.unwrap();
    let active = lock_account_tx(&mut tx, w.fx.org_a, *w.fx.user_a.as_uuid())
        .await
        .unwrap();
    assert_eq!(active, Some(false), "renewal and request boundary");
}
