// SPDX-License-Identifier: LicenseRef-Proprietary
//! The daily job empties the rows as the program writes them: sign-ins, looks at personal data, changed rights.
use super::*;
use console_kernel_core::{AuditAction, AuditEvent, TraceContext};
use console_platform_audit_chain::{
    ChainReportKind, InMemoryEd25519Signer, ROWS_A_DAY, SealConfig, SealSigner, empty_next,
    everyone, seal_org_once, verify_org_chain,
};
use console_platform_db::with_audits;
use console_platform_test_support::{governed_erase, runtime_role_pool, seed_org_and_super_admin};
use sqlx::{ConnectOptions, postgres::PgPoolOptions};
use std::sync::Arc;

const EMPTIED: [&str; 9] = [
    "access.grants.apply",
    "auth.login",
    "auth.logout",
    "auth.otp.consume",
    "auth.otp.redeem",
    "auth.otp.signin",
    "auth.refresh",
    "auth.refresh.issue",
    "directory.list_read",
];

/// Everything through the program's own writers, then made four years old.
async fn four_years_ago(owner: &PgPool) {
    let key = SigningKey::generate();
    let private_pem = key.to_pkcs8_pem(LineEnding::LF).unwrap().to_string();
    let public_pem = key
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let service = build_router(app_state(owner.clone(), private_pem, public_pem).unwrap());
    let branch = seed_branch(owner, "Kept Region", "Kept Branch").await;
    let user =
        seed_user_with_branch(owner, "Morgan Lee", "010-4000-0000", "SUPER_ADMIN", branch).await;

    let wrong = json!({ "otp": "A".repeat(OTP_LEN) });
    let refused = post_raw(service.clone(), "/api/v1/auth/otp/redeem", None, wrong).await;
    assert!(refused.status().is_client_error());
    let (access, mut passkey, credential) = passkey_session_with_key(&service, owner, user).await;
    let looked = get_status(&service, "/api/v1/directory/people", &access).await;
    assert_eq!(looked, StatusCode::OK);
    let again = usernameless_login(&service, &mut passkey, &credential).await;
    let spent = json!({ "refresh_token": again.refresh_token });
    let renewed = post_raw(service.clone(), "/api/v1/auth/token/refresh", None, spent).await;
    let renewed: TokenPairResponse = renewed.into_json(StatusCode::OK).await;
    let leaving = json!({ "refresh_token": renewed.refresh_token });
    let left = post_raw(service, "/api/v1/auth/logout", None, leaving).await;
    assert_eq!(left.status(), StatusCode::NO_CONTENT);
    with_audits(owner, OrgId::one(), move |_tx| {
        Box::pin(async move {
            let granted = AuditEvent::new(
                Some(user),
                AuditAction::new("access.grants.apply").unwrap(),
                "access_grant",
                Uuid::new_v4().to_string(),
                TraceContext::generate(),
                OffsetDateTime::now_utc(),
            )
            .with_org(OrgId::one());
            Ok::<_, console_platform_db::DbError>(((), vec![granted]))
        })
    })
    .await
    .unwrap();

    let mut tx = owner.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE audit_events SET created_at = created_at - interval '4 years', occurred_at = occurred_at - interval '4 years'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // The writer names the version of every setting; the row it refused holds nobody's name or address.
    let (named, unversioned): (Vec<String>, i64) = sqlx::query_as(
        "SELECT array_agg(DISTINCT action) FILTER (WHERE actor_display = 'Morgan Lee' AND action = ANY($1)),
                count(*) FILTER (WHERE org_id = $2 AND COALESCE(decision_snapshot, '{}') = '{}')
           FROM audit_events",
    )
    .bind(EMPTIED)
    .bind(OrgId::one().as_uuid())
    .fetch_one(owner)
    .await
    .unwrap();
    assert_eq!(
        (named, unversioned),
        (EMPTIED.map(str::to_owned).to_vec(), 0)
    );
    let anonymous: Vec<bool> = sqlx::query_scalar(
        "SELECT num_nonnulls(actor, actor_display, ip, user_agent, device, reason) = 0 FROM audit_events WHERE action = 'auth.otp.redeem_failed'",
    )
    .fetch_all(owner)
    .await
    .unwrap();
    assert_eq!(anonymous, [true]);
}

async fn run_the_day(rt: &PgPool, signer: &Arc<dyn SealSigner>) {
    let (mut waiting, mut left) = (everyone(rt).await.unwrap(), ROWS_A_DAY);
    while !waiting.is_empty() {
        empty_next(rt, Some(signer), &mut waiting, &mut left).await;
    }
}

/// The acts of the company's rows that were emptied, and that none of those keeps a name or lost its versions.
async fn emptied(owner: &PgPool) -> Vec<String> {
    let left: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND emptied_at IS NOT NULL
            AND (num_nonnulls(actor_display, ip, user_agent, device, reason) > 0 OR decision_snapshot = '{}')",
    )
    .bind(OrgId::one().as_uuid())
    .fetch_one(owner)
    .await
    .unwrap();
    assert_eq!(left, 0);
    sqlx::query_scalar(
        "SELECT DISTINCT action FROM audit_events WHERE org_id = $1 AND emptied_at IS NOT NULL ORDER BY action",
    )
    .bind(OrgId::one().as_uuid())
    .fetch_all(owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_customer_keeps_every_act_but_not_who_signed_in_from_where(owner: PgPool) {
    four_years_ago(&owner).await;
    let rt = runtime_role_pool(&owner).await;
    let signer: Arc<dyn SealSigner> = Arc::new(InMemoryEd25519Signer::generate().unwrap());
    let (config, now) = (SealConfig::default(), OffsetDateTime::now_utc());
    let sealed = seal_org_once(&rt, OrgId::one(), &signer, now, &config).await;
    assert!(sealed.unwrap().is_some());

    run_the_day(&rt, &signer).await;

    assert_eq!(emptied(&owner).await, EMPTIED);
    // The most frequent act of all keeps its values, so that it stays on its page.
    let renewed: Vec<bool> = sqlx::query_scalar(
        "SELECT num_nulls(after_snap -> 'family_id', NULLIF(after_snap -> 'expires_at', 'null')) = 0 FROM audit_events WHERE action = 'auth.refresh'",
    )
    .fetch_all(&owner)
    .await
    .unwrap();
    assert_eq!(renewed, [true]);
    let report = verify_org_chain(&rt, OrgId::one(), &signer, now, &config).await;
    assert_eq!(report.unwrap().kind, ChainReportKind::Ok);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_removed_companys_acts_all_lose_their_names(owner: PgPool) {
    four_years_ago(&owner).await;
    let rt = runtime_role_pool(&owner).await;
    let signer: Arc<dyn SealSigner> = Arc::new(InMemoryEd25519Signer::generate().unwrap());
    // The years as a customer: what has no retention then stays, and gets one with the removal.
    run_the_day(&rt, &signer).await;
    let approver = seed_org_and_super_admin(&owner, *OrgId::platform().as_uuid(), "Approver").await;
    sqlx::query("UPDATE organizations SET status = 'ARCHIVED' WHERE id = $1")
        .bind(OrgId::one().as_uuid())
        .execute(&owner)
        .await
        .unwrap();
    governed_erase::due(&owner, *OrgId::one().as_uuid(), *approver.as_uuid()).await;
    let force = PgPoolOptions::new()
        .connect(
            owner
                .connect_options()
                .as_ref()
                .clone()
                .username("console_platform_force_cmd")
                .password(&std::env::var("CONSOLE_TEST_FORCE_PASSWORD").unwrap())
                .to_url_lossy()
                .as_str(),
        )
        .await
        .unwrap();
    let erased: i64 =
        sqlx::query_scalar("SELECT platform_run_tenant_erase(platform_claim_due_tenant_erase())")
            .fetch_one(&force)
            .await
            .unwrap();
    assert_eq!(erased, 1);

    run_the_day(&rt, &signer).await;

    let whole: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND emptied_at IS NULL AND created_at < now() - interval '3 years'",
    )
    .bind(OrgId::one().as_uuid())
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(whole, 0);
    let emptied = emptied(&owner).await;
    assert!(
        EMPTIED
            .iter()
            .chain(&["auth.passkey.register"])
            .all(|act| emptied.contains(&(*act).to_owned())),
        "{emptied:?}"
    );
}
