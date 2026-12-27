// SPDX-License-Identifier: LicenseRef-Proprietary
//! A further phone comes in with a code its owner made on a signed-in one.
use super::lost_phone::{HANDOFF, REDEEM, code, post, signed_in};
use super::*;
use webauthn_authenticator_rs::{WebauthnAuthenticator, softpasskey::SoftPasskey};

const START: &str = "/api/v1/auth/passkey/register/start";
const FINISH: &str = "/api/v1/auth/passkey/register/finish";

/// What another phone holds after it typed the code.
async fn on_new_phone(f: &Fixture, otp: &str) -> Value {
    post(f, REDEEM, None, json!({ "otp": otp }), StatusCode::OK).await
}

fn new_key(challenge: &Value) -> Value {
    let mut challenge = challenge.clone();
    challenge["publicKey"]["authenticatorSelection"]["requireResidentKey"] = json!(false);
    let credential = WebauthnAuthenticator::new(SoftPasskey::new(true))
        .do_registration(
            "https://auth.example.com".parse().unwrap(),
            serde_json::from_value(challenge).unwrap(),
        )
        .unwrap();
    serde_json::to_value(credential).unwrap()
}

async fn notices(f: &Fixture) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT body FROM notifications WHERE category = 'sign_in' ORDER BY created_at",
    )
    .fetch_all(&f.owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_code_from_the_old_phone_lets_a_new_one_in(owner: PgPool) {
    let mut f = Fixture::new(owner).await;
    let otp = code(&mut f).await;
    let session = on_new_phone(&f, &otp).await;
    assert_eq!(session["requires_passkey_setup"], true);
    let token = session["access_token"].as_str().unwrap();
    // The code opens the registration and nothing else.
    assert!(!signed_in(&f, token).await);
    // It stays so when the page is loaded again.
    let renewed = post(
        &f,
        "/api/v1/auth/token/refresh",
        None,
        json!({ "refresh_token": session["refresh_token"] }),
        StatusCode::OK,
    )
    .await;
    assert_eq!(renewed["requires_passkey_setup"], true);
    let token = renewed["access_token"].as_str().unwrap();

    let started = post(&f, START, Some(token), json!({}), StatusCode::OK).await;
    let finish = json!({ "ceremony_id": started["ceremony_id"], "credential": new_key(&started["challenge"]) });
    post(&f, FINISH, Some(token), finish, StatusCode::CREATED).await;
    let keys: i64 = sqlx::query_scalar("SELECT count(*) FROM auth_webauthn_credentials")
        .fetch_one(&f.owner)
        .await
        .unwrap();
    assert_eq!(keys, 2);
    assert_eq!(notices(&f).await, ["sign_in.passkey_added.v1"]);
    // One code, one phone.
    post(&f, START, Some(token), json!({}), StatusCode::UNAUTHORIZED).await;
    post(
        &f,
        REDEEM,
        None,
        json!({ "otp": otp }),
        StatusCode::UNAUTHORIZED,
    )
    .await;
}

/// The passkey asserted for the code stands for the one a new phone cannot assert; no other code does.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_a_code_made_with_a_passkey_adds_a_phone_without_one(owner: PgPool) {
    let mut f = Fixture::new(owner).await;
    post(
        &f,
        HANDOFF,
        Some(&f.token),
        json!({}),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let otp = code(&mut f).await;
    // The same code without the mark, as the previous release and every other code leave it.
    sqlx::query("UPDATE auth_bootstrap_credentials SET adds_passkey = NULL WHERE adds_passkey")
        .execute(&f.owner)
        .await
        .unwrap();
    let session = on_new_phone(&f, &otp).await;
    assert_eq!(session["requires_passkey_setup"], false);
    let token = session["access_token"].as_str().unwrap();
    post(&f, START, Some(token), json!({}), StatusCode::UNAUTHORIZED).await;
}
