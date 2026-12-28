// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[path = "fixtures/ops_recovery.rs"]
mod fixture;
use console_platform_provisioning::{
    BootstrapCredentialStore, OpsRecoveryCommand as C, OpsRecoveryState, ProvisioningError,
};
use console_platform_test_support::soft_passkey::SoftKey;
use fixture::Harness;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

/// A new request is still possible after an issued one, with both people and the hold again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn ops_recovery_lost_or_expired_issue_restarts_the_same_two_person_hold(pool: PgPool) {
    let h = Harness::new(pool, true, true).await;
    let first = h.approved().await;
    h.force_hold_elapse(first).await;
    let issued = h.vendor(h.a, first, C::Issue).await.unwrap();
    let facts =
        h.p.read_ops_recovery(&h.runtime, h.org, true, OffsetDateTime::now_utc())
            .await
            .unwrap();
    assert!(facts.ops_enrolled && facts.recovery_available && !facts.ops_has_passkey);
    assert!(
        BootstrapCredentialStore::default()
            .redeem_otp(
                &h.runtime,
                issued.otp.as_ref().unwrap(),
                issued.expires_at.unwrap()
            )
            .await
            .is_err()
    );
    let second = h.open().await;
    let facts =
        h.p.read_ops_recovery(&h.runtime, h.org, true, OffsetDateTime::now_utc())
            .await
            .unwrap();
    assert_eq!(facts.state, Some(OpsRecoveryState::WaitingApproval));
    h.refusal(h.a, second, C::Issue, "ops_recovery_not_approved")
        .await;
    h.vendor(h.b, second, C::Approve).await.unwrap();
    h.refusal(h.a, second, C::Issue, "ops_recovery_hold_active")
        .await;
    h.force_hold_elapse(second).await;
    let replacement = h.vendor(h.a, second, C::Issue).await.unwrap();
    assert_ne!(issued.otp, replacement.otp);
    assert!(
        BootstrapCredentialStore::default()
            .redeem_otp(
                &h.runtime,
                issued.otp.as_ref().unwrap(),
                OffsetDateTime::now_utc()
            )
            .await
            .is_err()
    );
    assert!(
        BootstrapCredentialStore::default()
            .redeem_otp(
                &h.runtime,
                replacement.otp.as_ref().unwrap(),
                OffsetDateTime::now_utc()
            )
            .await
            .is_ok()
    );
    let codes:i64=sqlx::query_scalar("SELECT count(*) FROM auth_bootstrap_credentials WHERE user_id=$1 AND consumed_at IS NULL AND revoked_at IS NULL").bind(h.ops.as_uuid()).fetch_one(&h.owner).await.unwrap();
    assert_eq!(codes, 1);
    let notices: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE org_id=$1 AND category='tenant.ops_recovery'",
    )
    .bind(h.org.as_uuid())
    .fetch_one(&h.owner)
    .await
    .unwrap();
    assert_eq!(notices, 4);
    assert_ne!(first, second);
    assert_ne!(second, Uuid::nil());
}

/// Ten minutes are short on a telephone: the approved request serves until somebody has a passkey again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn ops_recovery_gives_fresh_codes_until_one_is_used(pool: PgPool) {
    let h = Harness::new(pool, true, true).await;
    let id = h.approved().await;
    h.force_hold_elapse(id).await;
    let redeem = async |code: &str| {
        BootstrapCredentialStore::default()
            .redeem_otp(&h.runtime, code, OffsetDateTime::now_utc())
            .await
    };
    let first = h.vendor(h.a, id, C::Issue).await.unwrap().otp.unwrap();
    let second = h.vendor(h.b, id, C::Issue).await.unwrap().otp.unwrap();
    assert!(redeem(&first).await.is_err(), "each new code ends the last");
    assert!(redeem(&second).await.is_ok());
    // Opened, but the passkey never came: the person is still locked out.
    let third = h.vendor(h.a, id, C::Issue).await.unwrap().otp.unwrap();
    assert!(redeem(&third).await.is_ok());
    let issued: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM audit_events WHERE org_id=$1 AND action='platform.tenant.ops_recovery.issue'), \
         (SELECT count(*) FROM notifications WHERE org_id=$1 AND category='tenant.ops_recovery')",
    )
    .bind(h.org.as_uuid())
    .fetch_one(&h.owner)
    .await
    .unwrap();
    assert_eq!(issued, (3, 4), "every code is written down and announced");
    SoftKey::enroll(&h.owner, h.org, h.ops).await;
    assert!(matches!(
        h.vendor(h.a, id, C::Issue).await,
        Err(ProvisioningError::Conflict(_))
    ));
}

/// A code read out to the wrong person is stopped by either operator, also when it has already opened a session.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_issued_recovery_can_be_cancelled(pool: PgPool) {
    let h = Harness::new(pool, true, true).await;
    let id = h.approved().await;
    h.force_hold_elapse(id).await;
    let code = h.vendor(h.a, id, C::Issue).await.unwrap().otp.unwrap();
    let family = h.seed_session().await;
    let cancel = || C::Cancel {
        reason: "wrong person".into(),
    };
    h.vendor(h.b, id, cancel()).await.unwrap();
    assert!(
        BootstrapCredentialStore::default()
            .redeem_otp(&h.runtime, &code, OffsetDateTime::now_utc())
            .await
            .is_err()
    );
    let (ended, by): (bool, Option<Uuid>) = sqlx::query_as(
        "SELECT (SELECT revoked_at IS NOT NULL FROM auth_refresh_token_families WHERE id=$1), \
         (SELECT actor FROM audit_events WHERE org_id=$2 AND action='auth.logout.everywhere')",
    )
    .bind(family)
    .bind(h.org.as_uuid())
    .fetch_one(&h.owner)
    .await
    .unwrap();
    assert_eq!((ended, by), (true, Some(*h.b.as_uuid())));
    for command in [C::Issue, cancel()] {
        h.refusal(h.a, id, command, "ops_recovery_cancelled").await;
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_issued_recovery_ends_a_day_after_its_first_code(pool: PgPool) {
    let h = Harness::new(pool, true, true).await;
    let id = h.approved().await;
    h.force_hold_elapse(id).await;
    h.vendor(h.a, id, C::Issue).await.unwrap();
    let age = async |hours: i32| {
        sqlx::query("UPDATE ops_recovery_requests SET hold_until=hold_until-make_interval(hours=>$2), issued_at=issued_at-make_interval(hours=>$2) WHERE id=$1")
            .bind(id).bind(hours).execute(&h.owner).await.unwrap();
    };
    age(23).await;
    // A later code does not push the end away.
    h.vendor(h.a, id, C::Issue).await.unwrap();
    age(1).await;
    for command in [
        C::Issue,
        C::Cancel {
            reason: "late".into(),
        },
    ] {
        assert!(matches!(
            h.vendor(h.a, id, command).await,
            Err(ProvisioningError::Conflict(_))
        ));
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_newer_recovery_request_ends_the_older_one(pool: PgPool) {
    let h = Harness::new(pool, true, true).await;
    let id = h.approved().await;
    h.force_hold_elapse(id).await;
    h.vendor(h.a, id, C::Issue).await.unwrap();
    h.open().await;
    assert!(matches!(
        h.vendor(h.a, id, C::Issue).await,
        Err(ProvisioningError::Conflict(_))
    ));
}
