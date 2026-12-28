// SPDX-License-Identifier: LicenseRef-Proprietary
//! A request asks whether this account ever registered a passkey, not whether it holds one now.
use super::fixture::*;
use console_kernel_core::UserId;
use console_platform_email::{StubEmailMode, StubEmailSender};
use console_platform_provisioning::ops_self_recovery::{
    RecoveryChannel, RecoveryContactCipher, generate_recovery_codes, issue_recovery_challenge,
    redeem_recovery_code_in_tx, upsert_recovery_contact,
};
use console_platform_provisioning::{
    BootstrapCredentialStore, OpsRecoveryCommand as C, OpsRecoveryRead,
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
    assert!(facts(&h).await.recovery_available, "the page offers it");
    h.open().await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn is_for_the_oldest_holder_who_ever_registered(pool: PgPool) {
    let h = Harness::new(pool, true, false).await;
    let second = UserId::from_uuid(sqlx::query_scalar("INSERT INTO users(display_name,roles,org_id,is_active,is_tenant_ops) VALUES('Second Holder','{}',$1,true,true) RETURNING id")
        .bind(h.org.as_uuid()).fetch_one(&h.owner).await.unwrap());
    let read = facts(&h).await;
    assert!(!read.recovery_available && read.holder_name.is_none());
    h.refusal(h.a, Uuid::new_v4(), open(), "ops_recovery_not_enrolled")
        .await;

    SoftKey::enroll(&h.owner, h.org, second).await;
    sqlx::query("DELETE FROM auth_webauthn_credentials WHERE user_id=$1")
        .bind(second.as_uuid())
        .execute(&h.owner)
        .await
        .unwrap();
    let read = facts(&h).await;
    assert!(read.recovery_available && !read.ops_has_passkey);
    assert_eq!(read.holder_name.as_deref(), Some("Second Holder"));
    let id = h.open().await;

    // The older holder, registering meanwhile, is the next request's and not this one's.
    SoftKey::enroll(&h.owner, h.org, h.ops).await;
    assert_eq!(
        facts(&h).await.holder_name.as_deref(),
        Some("Second Holder")
    );
    h.vendor(h.b, id, C::Approve).await.unwrap();
    h.force_hold_elapse(id).await;
    let token = h.vendor(h.a, id, C::Issue).await.unwrap().otp.unwrap();
    let redeemed = BootstrapCredentialStore::default()
        .redeem_otp(&h.runtime, &token, OffsetDateTime::now_utc())
        .await
        .unwrap();
    assert_eq!(redeemed.user_id, *second.as_uuid());
    // The older holder's passkey says nothing about the one who got the code: a fresh one stays possible, under their name.
    let read = facts(&h).await;
    assert!(!read.ops_has_passkey);
    assert_eq!(read.holder_name.as_deref(), Some("Second Holder"));
    h.vendor(h.a, id, C::Issue).await.unwrap();
    SoftKey::enroll(&h.owner, h.org, second).await;
    let read = facts(&h).await;
    assert!(read.ops_has_passkey);
    let next = read.holder_name;
    assert!(next.is_some_and(|name| name != "Second Holder"));
    // Handed over the same day, the recovery stays used: the mark has gone, the passkey has not.
    sqlx::query("UPDATE users SET is_tenant_ops=false WHERE id=$1")
        .bind(second.as_uuid())
        .execute(&h.owner)
        .await
        .unwrap();
    assert!(facts(&h).await.ops_has_passkey);
    let member =
        h.p.read_ops_recovery(&h.runtime, h.org, false, OffsetDateTime::now_utc())
            .await
            .unwrap();
    assert!(
        member.holder_name.is_none(),
        "every member reads that answer"
    );
}

async fn facts(h: &Harness) -> OpsRecoveryRead {
    h.p.read_ops_recovery(&h.runtime, h.org, true, OffsetDateTime::now_utc())
        .await
        .unwrap()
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
