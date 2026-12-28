// SPDX-License-Identifier: LicenseRef-Proprietary
//! After its reset another ops holder's account has no passkey, like one before the first sign-in.

use super::*;
use console_platform_auth_rest::ADMIN_OTP_ISSUE_PATH;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_lost_code_of_another_ops_holder_is_sent_again_and_never_shown(owner: PgPool) {
    let rig = Rig::new(owner).await;
    let mut key = SoftKey::enroll(&rig.owner, rig.org, rig.ops).await;
    let jwt = login_and_consent(&rig, &rig.ops_identifier, &mut key).await;
    let other: Uuid = sqlx::query_scalar(
        "INSERT INTO users (display_name, roles, org_id, is_active, is_tenant_ops) VALUES ('Second Ops Holder', ARRAY['SUPER_ADMIN'], $1, true, true) RETURNING id",
    )
    .bind(rig.org.as_uuid())
    .fetch_one(&rig.owner)
    .await
    .unwrap();
    SoftKey::enroll(&rig.owner, rig.org, UserId::from_uuid(other)).await;
    upsert_recovery_contact(
        &rig.rt,
        &rig.cipher,
        rig.org,
        other,
        RecoveryChannel::Email,
        "holder2@example.com",
        OffsetDateTime::now_utc(),
    )
    .await
    .unwrap();

    let mut answers = Vec::new();
    for path in [
        ADMIN_CREDENTIAL_RESET_PATH,
        ADMIN_OTP_ISSUE_PATH,
        ADMIN_CREDENTIAL_RESET_PATH,
    ] {
        let step_up = key.step_up(&rig.owner).await;
        let body = json!({ "user_id": other, "step_up": step_up });
        answers.push(rig.call(Method::POST, path, Some(&jwt), Some(body)).await);
    }
    let [(reset, first), (issue, refused), (again, second)] = &answers[..] else {
        panic!("{answers:?}");
    };
    assert_eq!((*reset, &first["otp"]), (StatusCode::OK, &json!("")));
    assert_eq!(
        (*issue, &refused["error"]["code"]),
        (
            StatusCode::FORBIDDEN,
            &json!("credential_reset_authority_required")
        ),
        "a code made here would be shown to the person asking"
    );
    assert_eq!((*again, &second["otp"]), (StatusCode::OK, &json!("")));

    let mails = rig.mailer.0.lock().unwrap().clone();
    let [(_, lost), (to, sent)] = &mails[..] else {
        panic!("one mail for each reset, not {}", mails.len());
    };
    assert_eq!(to, "holder2@example.com");
    let store = BootstrapCredentialStore::default();
    let now = OffsetDateTime::now_utc();
    assert!(store.redeem_otp(&rig.rt, lost, now).await.is_err());
    let redeemed = store.redeem_otp(&rig.rt, sent, now).await.unwrap();
    assert_eq!(redeemed.user_id, other);
}
