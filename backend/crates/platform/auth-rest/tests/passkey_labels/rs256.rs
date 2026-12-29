// SPDX-License-Identifier: LicenseRef-Proprietary
//! A PC whose passkey signs with RS256, as Windows Hello's often does, through the routes a
//! browser calls.
use super::lost_phone::post;
use super::*;

#[path = "../../../auth/tests/support/software_key.rs"]
mod software_key;
use software_key::{RS256, SoftwareKey};

const LOGIN_START: &str = "/api/v1/auth/passkey/login/start";
const LOGIN_FINISH: &str = "/api/v1/auth/passkey/login/finish";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_rs256_key_is_added_signs_in_and_confirms_an_action(owner: PgPool) {
    let mut f = Fixture::new(owner).await;
    let step_up = f.soft.step_up(&f.owner).await;
    let token = Some(f.token.as_str());
    let started = post(
        &f,
        "/api/v1/auth/passkey/register/start",
        token,
        json!({ "step_up": step_up }),
        StatusCode::OK,
    )
    .await;
    let mut key = SoftwareKey::new(RS256);
    let added = json!({ "ceremony_id": started["ceremony_id"], "credential": key.attest(&started["challenge"]) });
    let finish = "/api/v1/auth/passkey/register/finish";
    let added = post(&f, finish, token, added, StatusCode::CREATED).await;

    let login = || post(&f, LOGIN_START, None, json!({}), StatusCode::OK);
    let (started, another) = (login().await, login().await);
    let answer = |credential: Value| json!({ "ceremony_id": started["ceremony_id"], "credential": credential });
    let right = key.assert(&started["challenge"]);
    let mut wrong = right.clone();
    wrong["response"]["signature"] =
        SoftwareKey::new(RS256).assert(&started["challenge"])["response"]["signature"].clone();
    for refused in [wrong, key.assert(&another["challenge"])] {
        post(
            &f,
            LOGIN_FINISH,
            None,
            answer(refused),
            StatusCode::UNAUTHORIZED,
        )
        .await;
    }
    let tokens = post(
        &f,
        LOGIN_FINISH,
        None,
        answer(right.clone()),
        StatusCode::OK,
    )
    .await;
    post(
        &f,
        LOGIN_FINISH,
        None,
        answer(right),
        StatusCode::UNAUTHORIZED,
    )
    .await;

    // In that session the new key confirms the removal of the old one.
    let started = login().await;
    let step_up = json!({ "ceremony_id": started["ceremony_id"], "credential": key.assert(&started["challenge"]) });
    let (status, removed) = request(
        &f.app,
        "DELETE",
        &format!("/api/v1/auth/passkeys/{}", f.key),
        tokens["access_token"].as_str(),
        json!({ "step_up": step_up }),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{removed}");
    let left: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM auth_webauthn_credentials")
        .fetch_all(&f.owner)
        .await
        .unwrap();
    assert_eq!(json!(left), json!([added["passkey_id"]]));
}
