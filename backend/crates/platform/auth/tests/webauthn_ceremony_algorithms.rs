// SPDX-License-Identifier: LicenseRef-Proprietary
//! Every key algorithm the server offers goes through registration, sign-in and step-up, and is
//! refused with a wrong signature, a changed challenge and a replay. RS256 is what Windows Hello
//! often picks.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use console_kernel_core::OrgId;
use console_platform_auth::{
    AuthError, MobilePasskeyStepUpAssertion, MobilePasskeyStepUpBinding,
    MobilePasskeyStepUpEnvelope, MobilePasskeyStepUpVerificationError, MobileStepUpActionKind,
    PasskeyRegistrationStart, PasskeyService, WebauthnSettings,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Duration;
use url::Url;
use uuid::Uuid;

#[path = "support/software_key.rs"]
mod software_key;
use software_key::{ES256, RS256, SoftwareKey};

fn service() -> PasskeyService {
    PasskeyService::new(WebauthnSettings {
        rp_id: "example.com".to_owned(),
        rp_origin: Url::parse("https://auth.example.com").unwrap(),
        rp_name: "Console".to_owned(),
        extra_allowed_origins: vec![],
        ceremony_ttl: Duration::minutes(5),
    })
    .unwrap()
}

fn sent(challenge: impl Serialize) -> Value {
    serde_json::to_value(challenge).unwrap()
}

fn received<T: DeserializeOwned>(credential: &Value) -> T {
    serde_json::from_value(credential.clone()).unwrap()
}

/// Answers to `challenge` that the server must refuse. Each differs from the right one in the
/// named part only.
fn forged(
    key: &mut SoftwareKey,
    challenge: &Value,
    another: &Value,
    algorithm: i64,
) -> [(&'static str, Value); 4] {
    let right = key.assert(challenge);
    let mut foreign = right.clone();
    foreign["response"]["signature"] =
        SoftwareKey::new(algorithm).assert(challenge)["response"]["signature"].clone();
    let mut damaged = right.clone();
    let mut signature = URL_SAFE_NO_PAD
        .decode(right["response"]["signature"].as_str().unwrap())
        .unwrap();
    *signature.last_mut().unwrap() ^= 1;
    damaged["response"]["signature"] = json!(URL_SAFE_NO_PAD.encode(signature));
    let elsewhere = key.assert(another);
    let mut rewritten = elsewhere.clone();
    rewritten["response"]["clientDataJSON"] = right["response"]["clientDataJSON"].clone();
    [
        ("another key's signature", foreign),
        ("a damaged signature", damaged),
        ("another challenge", elsewhere),
        ("the challenge rewritten after signing", rewritten),
    ]
}

async fn registers_signs_in_and_steps_up(pool: PgPool, algorithm: i64) {
    let service = service();
    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (display_name, roles, org_id) VALUES ('Passkey User', '{}', $1) RETURNING id",
    )
    .bind(*OrgId::one().as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();

    let start = || {
        let user = PasskeyRegistrationStart {
            user_id,
            username: "passkey.user".to_owned(),
            display_name: "Passkey User".to_owned(),
        };
        service.start_registration(&pool, OrgId::one(), user)
    };
    let (registration, another) = (start().await.unwrap(), start().await.unwrap());
    let challenge = sent(&registration.challenge);
    // One more algorithm here needs a key in `software_key` and a test below.
    assert_eq!(
        challenge["publicKey"]["pubKeyCredParams"],
        json!([{ "type": "public-key", "alg": ES256 }, { "type": "public-key", "alg": RS256 }])
    );
    assert_eq!(challenge["publicKey"]["attestation"], "none");
    let mut key = SoftwareKey::new(algorithm);
    let attested = key.attest(&challenge);
    let finish = |ceremony_id| {
        service.finish_registration(&pool, OrgId::one(), ceremony_id, received(&attested))
    };
    let refused = finish(another.ceremony_id).await;
    assert!(
        matches!(refused, Err(AuthError::Webauthn(_))),
        "{refused:?}"
    );
    let stored = finish(registration.ceremony_id).await.unwrap();
    assert_eq!(stored.user_id, user_id);
    let replay = finish(registration.ceremony_id).await;
    assert!(
        matches!(replay, Err(AuthError::InvalidStoredData(_))),
        "{replay:?}"
    );

    let sign_in = service.start_authentication(&pool).await.unwrap();
    let another = service.start_authentication(&pool).await.unwrap();
    let challenge = sent(&sign_in.challenge);
    let another = sent(&another.challenge);
    let finish = |credential: &Value| {
        service.finish_authentication(&pool, sign_in.ceremony_id, received(credential))
    };
    for (what, credential) in forged(&mut key, &challenge, &another, algorithm) {
        let refused = finish(&credential).await;
        assert!(
            matches!(refused, Err(AuthError::Webauthn(_))),
            "{what}: {refused:?}"
        );
    }
    let right = key.assert(&challenge);
    let outcome = finish(&right).await.unwrap();
    assert_eq!((outcome.user_id, outcome.passkey_id), (user_id, stored.id));
    let replay = finish(&right).await;
    assert!(
        matches!(replay, Err(AuthError::InvalidStoredData(_))),
        "{replay:?}"
    );

    let action = MobilePasskeyStepUpBinding::bound(
        MobileStepUpActionKind::ExceptionDecide,
        Uuid::new_v4(),
        "9f".repeat(32),
    );
    let step_up = service
        .start_mobile_step_up(&pool, user_id, action.clone())
        .await
        .unwrap();
    let challenge = sent(&step_up.challenge);
    let confirm = |credential: &Value| {
        let envelope = MobilePasskeyStepUpEnvelope {
            binding: action.clone(),
            assertion: MobilePasskeyStepUpAssertion {
                ceremony_id: step_up.ceremony_id,
                credential: received(credential),
            },
        };
        service.verify_mobile_step_up_for_user(&pool, envelope, user_id, &action)
    };
    for (what, credential) in forged(&mut key, &challenge, &another, algorithm) {
        let refused = confirm(&credential).await;
        assert!(
            matches!(
                refused,
                Err(MobilePasskeyStepUpVerificationError::Auth(
                    AuthError::Webauthn(_)
                ))
            ),
            "{what}: {refused:?}"
        );
    }
    let right = key.assert(&challenge);
    confirm(&right).await.unwrap();
    let replay = confirm(&right).await;
    assert!(
        matches!(
            replay,
            Err(MobilePasskeyStepUpVerificationError::Auth(
                AuthError::InvalidStoredData(_)
            ))
        ),
        "{replay:?}"
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_es256_key_registers_signs_in_and_steps_up(pool: PgPool) {
    registers_signs_in_and_steps_up(pool, ES256).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_rs256_key_registers_signs_in_and_steps_up(pool: PgPool) {
    registers_signs_in_and_steps_up(pool, RS256).await;
}

/// One migrator for every `#[sqlx::test]` in this file (expanded once, not per test).
static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../db/migrations");
