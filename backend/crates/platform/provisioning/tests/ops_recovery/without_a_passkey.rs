// SPDX-License-Identifier: LicenseRef-Proprietary
//! A request asks whether this account ever registered a passkey, not whether it holds one now.
use super::fixture::*;
use console_kernel_core::UserId;
use console_platform_email::{StubEmailMode, StubEmailSender};
use console_platform_provisioning::BootstrapCredentialStore;
use console_platform_provisioning::ops_self_recovery::{
    RecoveryChannel, RecoveryContactCipher, generate_recovery_codes, issue_recovery_challenge,
    redeem_recovery_code_in_tx, upsert_recovery_contact,
};
use console_platform_test_support::soft_passkey::SoftKey;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn opens_after_a_recovery_code_took_the_last_passkey(pool: PgPool) {
    let h = Harness::new(pool, true, true).await;
    redeem_a_recovery_code(&h).await;
    let held: i64 =
        sqlx::query_scalar("SELECT count(*) FROM auth_webauthn_credentials WHERE user_id=$1")
            .bind(h.ops.as_uuid())
            .fetch_one(&h.owner)
            .await
            .unwrap();
    assert_eq!(held, 0);
    h.open().await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn stays_closed_to_a_holder_who_never_registered_beside_one_who_did(pool: PgPool) {
    let h = Harness::new(pool, true, false).await;
    let other: Uuid = sqlx::query_scalar("INSERT INTO users(display_name,roles,org_id,is_active,is_tenant_ops) VALUES('Second Holder',ARRAY['SUPER_ADMIN'],$1,true,true) RETURNING id")
        .bind(h.org.as_uuid()).fetch_one(&h.owner).await.unwrap();
    SoftKey::enroll(&h.owner, h.org, UserId::from_uuid(other)).await;
    let facts =
        h.p.read_ops_recovery(&h.runtime, h.org, true, OffsetDateTime::now_utc())
            .await
            .unwrap();
    assert!(facts.ops_enrolled, "the company counts as enrolled");
    h.refusal(h.a, Uuid::new_v4(), open(), "ops_recovery_not_enrolled")
        .await;
}

async fn redeem_a_recovery_code(h: &Harness) {
    let now = OffsetDateTime::now_utc();
    let (org, ops) = (h.org, *h.ops.as_uuid());
    let cipher = RecoveryContactCipher::dev_ephemeral().unwrap();
    let store = BootstrapCredentialStore::default();
    let mailbox = "holder@example.com";
    let channel = RecoveryChannel::Email;
    upsert_recovery_contact(&h.runtime, &cipher, org, ops, channel, mailbox, now)
        .await
        .unwrap();
    let batch = generate_recovery_codes(&h.runtime, &store, org, ops, now)
        .await
        .unwrap();
    let identifier: String = sqlx::query_scalar("SELECT s.login || '@' || o.slug FROM user_sign_in_ids s JOIN organizations o ON o.id=s.org_id WHERE s.user_id=$1 AND s.retired_at IS NULL")
        .bind(ops).fetch_one(&h.owner).await.unwrap();
    let mailer = StubEmailSender::new(StubEmailMode::Test);
    let challenge =
        issue_recovery_challenge(&h.runtime, &store, &cipher, &mailer, &identifier, now)
            .await
            .unwrap();
    let mut tx = h.runtime.begin().await.unwrap();
    redeem_recovery_code_in_tx(
        &mut tx,
        &store,
        &batch.codes[0],
        &challenge.debug_contact_code.unwrap(),
        now,
        Duration::minutes(10),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}
