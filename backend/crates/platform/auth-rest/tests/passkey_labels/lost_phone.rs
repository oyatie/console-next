// SPDX-License-Identifier: LicenseRef-Proprietary
//! A lost phone is signed out from another one its owner still holds.
use super::*;

pub(super) const HANDOFF: &str = "/api/v1/auth/passkey/enroll-handoff";
pub(super) const REDEEM: &str = "/api/v1/auth/otp/redeem";
const PASSKEYS: &str = "/api/v1/auth/passkeys";
const EVERYWHERE: &str = "/api/v1/auth/logout-everywhere";

pub(super) async fn post(
    f: &Fixture,
    uri: &str,
    token: Option<&str>,
    body: Value,
    expect: StatusCode,
) -> Value {
    let (status, answer) = request(&f.app, "POST", uri, token, body).await;
    assert_eq!(status, expect, "{uri}: {answer}");
    answer
}

/// The code the signed-in phone shows for another one.
pub(super) async fn code(f: &mut Fixture) -> String {
    let proof = f.soft.step_up(&f.owner).await;
    let made = post(
        f,
        HANDOFF,
        Some(&f.token),
        json!({ "step_up": proof }),
        StatusCode::OK,
    )
    .await;
    made["otp"].as_str().unwrap().to_owned()
}

pub(super) async fn signed_in(f: &Fixture, token: &str) -> bool {
    request(&f.app, "GET", PASSKEYS, Some(token), Value::Null)
        .await
        .0
        == StatusCode::OK
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn signing_out_everywhere_ends_every_session_and_keeps_the_passkeys(owner: PgPool) {
    let mut f = Fixture::new(owner).await;
    let other = f.sign_in().await;
    let otp = code(&mut f).await;
    assert!(signed_in(&f, &other).await && signed_in(&f, &f.token).await);
    post(&f, EVERYWHERE, None, json!({}), StatusCode::UNAUTHORIZED).await;
    post(
        &f,
        EVERYWHERE,
        Some(&f.token),
        json!({}),
        StatusCode::NO_CONTENT,
    )
    .await;
    assert!(!signed_in(&f, &other).await && !signed_in(&f, &f.token).await);
    // A code shown on the lost phone ends too.
    post(
        &f,
        REDEEM,
        None,
        json!({ "otp": otp }),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let again = f.sign_in().await;
    assert!(signed_in(&f, &again).await);
    // An administrator's answer to a reported phone is another record: this one must not close the report.
    let written: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_events WHERE action IN ('auth.logout.everywhere', 'auth.refresh.revoke_all')",
    )
    .fetch_all(&f.owner)
    .await
    .unwrap();
    assert_eq!(written, ["auth.logout.everywhere"]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn removing_a_lost_phones_passkey_signs_the_other_phones_out(owner: PgPool) {
    let mut f = Fixture::new(owner).await;
    let lost = f.sign_in().await;
    let user = UserId::from_uuid(
        sqlx::query_scalar("SELECT user_id FROM auth_webauthn_credentials LIMIT 1")
            .fetch_one(&f.owner)
            .await
            .unwrap(),
    );
    SoftKey::enroll(&f.owner, OrgId::one(), user).await;
    let gone: Uuid = sqlx::query_scalar("SELECT id FROM auth_webauthn_credentials WHERE id <> $1")
        .bind(f.key)
        .fetch_one(&f.owner)
        .await
        .unwrap();
    let proof = f.soft.step_up(&f.owner).await;
    let (status, answer) = request(
        &f.app,
        "DELETE",
        &format!("{PASSKEYS}/{gone}"),
        Some(&f.token),
        json!({ "step_up": proof }),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{answer}");
    assert!(!signed_in(&f, &lost).await);
    assert!(signed_in(&f, &f.token).await);
}
