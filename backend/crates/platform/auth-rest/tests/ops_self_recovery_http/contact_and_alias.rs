// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{Method, OTP_REDEEM_PATH, PgPool, Rig, StatusCode, Uuid, json};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn first_contact_writers_leave_a_decryptable_contact(owner: PgPool) {
    use console_platform_db::with_org_conn;
    use console_platform_provisioning::{
        ProvisioningError,
        ops_self_recovery::{
            ExposeSecret, RecoveryChannel, decrypt_recovery_contact_tx, upsert_recovery_contact,
        },
    };
    let rig = Rig::new(owner).await;
    let uid = *rig.ops.as_uuid();
    let org = rig.org;
    let now = time::OffsetDateTime::now_utc();
    let save = |value| {
        upsert_recovery_contact(
            &rig.rt,
            &rig.cipher,
            org,
            uid,
            RecoveryChannel::Email,
            value,
            now,
        )
    };
    let (first, second) = tokio::join!(save("first@example.com"), save("second@example.com"));
    first.unwrap();
    second.unwrap();
    let cipher = rig.cipher;
    let saved = with_org_conn::<_, _, ProvisioningError>(&rig.rt, org, move |tx| {
        Box::pin(async move { decrypt_recovery_contact_tx(tx, &cipher, org, uid).await })
    })
    .await
    .unwrap()
    .unwrap();
    assert!(["first@example.com", "second@example.com"].contains(&saved.1.expose_secret()));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn recovery_identifier_accepts_current_and_unexpired_aliases_only(owner: PgPool) {
    let rig = Rig::new(owner).await;
    let uid = rig.ops.as_uuid();
    let org = rig.org.as_uuid();
    for (alias, deadline) in [("oldlogin", "tomorrow"), ("expiredlogin", "yesterday")] {
        sqlx::query("INSERT INTO user_sign_in_ids(org_id,user_id,login,effective_date,reason_code,retired_at,alias_until)
                     VALUES($1,$2,$3,current_date,'RENAME',now()-interval '2 days',$4::text::timestamptz)")
            .bind(org).bind(uid).bind(alias).bind(deadline).execute(&rig.owner).await.unwrap();
    }
    for (slug, deadline) in [
        ("old-company", "tomorrow"),
        ("expired-company", "yesterday"),
    ] {
        sqlx::query(
            "INSERT INTO organization_domains(org_id,slug,retired_at,alias_until)
                      VALUES($1,$2,now()-interval '2 days',$3::text::timestamptz)",
        )
        .bind(org)
        .bind(slug)
        .bind(deadline)
        .execute(&rig.owner)
        .await
        .unwrap();
    }
    let (login, current_domain) = rig.ops_identifier.split_once('@').unwrap();
    for (input, domain, expected) in [
        (login, current_domain, Some(*uid)),
        ("OLDLOGIN", current_domain, Some(*uid)),
        (login, "old-company", Some(*uid)),
        ("oldlogin", "old-company", Some(*uid)),
        ("expiredlogin", current_domain, None),
        (login, "expired-company", None),
    ] {
        let actual: Option<Uuid> =
            sqlx::query_scalar("SELECT user_id FROM platform_resolve_recovery_identifier($1,$2)")
                .bind(input)
                .bind(domain)
                .fetch_optional(&rig.rt)
                .await
                .unwrap();
        assert_eq!(actual, expected);
    }
}

/// A wrong address would otherwise show only on the day the phone is gone.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_saved_address_gets_one_mail_and_only_the_holders(owner: PgPool) {
    let rig = Rig::new(owner).await;
    let (_, tokens) = rig
        .call(
            Method::POST,
            OTP_REDEEM_PATH,
            None,
            Some(json!({ "otp": rig.ops_otp })),
        )
        .await;
    let token = tokens["access_token"].as_str().unwrap();
    let save = async |value: &str| {
        rig.call(
            Method::PUT,
            "/api/v1/auth/recovery/contact",
            Some(token),
            Some(json!({ "channel": "EMAIL", "value": value, "consent_accepted": true })),
        )
        .await
        .0
    };
    let mailed = || -> Vec<String> {
        let mails = rig.mailer.2.lock().unwrap();
        mails.iter().map(|mail| mail.to.clone()).collect()
    };
    let holder = async |is: bool| {
        sqlx::query("UPDATE users SET is_tenant_ops = $2 WHERE id = $1")
            .bind(rig.ops.as_uuid())
            .bind(is)
            .execute(&rig.owner)
            .await
            .unwrap();
    };

    // A company is never without a holder.
    sqlx::query("INSERT INTO users (display_name, roles, org_id, is_active, is_tenant_ops) VALUES ('Second Holder', '{}', $1, true, true)")
        .bind(rig.org.as_uuid())
        .execute(&rig.owner)
        .await
        .unwrap();
    holder(false).await;
    assert_eq!(save("stranger@example.com").await, StatusCode::FORBIDDEN);
    assert!(mailed().is_empty(), "nobody else sends mail from here");
    holder(true).await;

    rig.mailer
        .1
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(
        save("Ops@Example.com").await,
        StatusCode::SERVICE_UNAVAILABLE
    );
    rig.mailer
        .1
        .store(false, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(save("Ops@Example.com").await, StatusCode::OK);
    assert_eq!(mailed(), ["ops@example.com"]);
    let text = rig.mailer.2.lock().unwrap()[0].text.clone();
    assert!(!text.contains(&rig.slug) && !text.contains("Recovery Tenant"));

    // This minute and the next, so the clock cannot open a fresh window in between.
    sqlx::query("INSERT INTO auth_rate_limit (client_key, endpoint, window_start, attempts) \
         SELECT 'user:' || $1, 'recovery_contact', date_trunc('minute', now()) + n * interval '1 minute', 3 FROM generate_series(0, 1) n \
         ON CONFLICT (client_key, endpoint, window_start) DO UPDATE SET attempts = 3")
        .bind(rig.ops.to_string())
        .execute(&rig.owner)
        .await
        .unwrap();
    assert_eq!(save("ops@example.com").await, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(mailed().len(), 1);
}
