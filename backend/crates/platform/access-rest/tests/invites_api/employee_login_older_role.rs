// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// regression: a role of the older kind stands in no title and no grant, but may open payroll.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_login_with_a_role_of_the_older_kind_is_no_plain_login(pool: PgPool) {
    let mut w = world(pool).await;
    let person = employee(&w, "Kim One", Some("1990-03-07")).await;
    let list = json!([{ "employee_id": person }]);
    let (_, out) = send(&mut w, list.clone(), "logins-older-role-0001-key").await;
    let issued = &out["issued"][0];
    assert!(hours_left(issued) > 24, "{issued}");
    let code = issued["otp"].as_str().unwrap().to_owned();
    let account: Uuid = issued["account_id"].as_str().unwrap().parse().unwrap();
    let role = Uuid::new_v4();
    for sql in [
        "INSERT INTO policy_roles (org_id, id, role_key, display_name, status) SELECT org_id, $1, 'older', 'Older role', 'ACTIVE' FROM users WHERE id = $2",
        "INSERT INTO policy_role_permissions (org_id, role_id, feature_key, permission_level) SELECT org_id, $1, 'payroll_run_read', 'allow' FROM users WHERE id = $2",
        "INSERT INTO user_role_assignments (org_id, user_id, role_id) SELECT org_id, id, $1 FROM users WHERE id = $2",
    ] {
        sqlx::query(sql)
            .bind(role)
            .bind(account)
            .execute(&w.owner)
            .await
            .unwrap();
    }

    // The code handed out before ends after the day every other code lives.
    assert!(matches!(
        redeem_at(&w, &code, Some("900307"), Duration::hours(25)).await,
        Err(ProvisioningError::InvalidBootstrapCredential)
    ));
    // The list leaves it to the account page, and there the code gets the short life.
    let (_, out) = send(&mut w, list, "logins-older-role-0002-key").await;
    assert_eq!(out["left_out"][0]["reason"], "HAS_ACCESS", "{out}");
    let (mut tx, now) = (w.rt.begin().await.unwrap(), OffsetDateTime::now_utc());
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(w.org.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let (code, _) = BootstrapCredentialStore::default()
        .issue_first_sign_in_tx(
            &mut tx,
            Some(w.ops),
            account,
            OrgId::from_uuid(w.org),
            now,
            Duration::hours(4),
        )
        .await
        .unwrap();
    assert!(!code.asks_birth_date);
    // The four hours count from the lock on the account, a moment after `now`.
    let left = code.expires_at - now;
    assert!(
        left >= Duration::hours(4) && left < Duration::hours(5),
        "{left}"
    );
}
