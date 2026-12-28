// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the code of a new login opens, and until when.
use super::*;
use console_kernel_core::TraceContext;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_code_for_a_week_opens_only_with_the_birth_date(pool: PgPool) {
    let mut w = world(pool).await;
    let person = employee(&w, "Kim One", Some("1990-03-07")).await;
    let list = json!([{ "employee_id": person }]);
    let (_, out) = send(&mut w, list.clone(), "logins-week-code-0001-key").await;
    let code = out["issued"][0]["otp"].as_str().unwrap().to_owned();

    assert!(matches!(
        redeem(&w, &code, None).await,
        Err(ProvisioningError::BirthDateRequired)
    ));
    for _ in 0..2 {
        assert!(matches!(
            redeem(&w, &code, Some("900308")).await,
            Err(ProvisioningError::WrongBirthDate)
        ));
    }
    // A date corrected in the record is the one that counts.
    sqlx::query("UPDATE employees SET birth_date = '1990-03-08' WHERE id = $1")
        .bind(person)
        .execute(&w.owner)
        .await
        .unwrap();
    assert!(matches!(
        redeem(&w, &code, Some("900307")).await,
        Err(ProvisioningError::WrongBirthDate)
    ));
    assert!(
        matches!(
            redeem(&w, &code, Some("900308")).await,
            Err(ProvisioningError::InvalidBootstrapCredential)
        ),
        "the third wrong date used the code up"
    );

    let (_, out) = send(&mut w, list.clone(), "logins-week-code-0002-key").await;
    let code = out["issued"][0]["otp"].as_str().unwrap().to_owned();
    let account = redeem_at(&w, &code, Some("900308"), Duration::days(6)).await;
    assert_eq!(json!(account.unwrap()), out["issued"][0]["account_id"]);

    // Somebody given a role meanwhile is no plain login: the code ends after a day.
    let (_, out) = send(&mut w, list, "logins-week-code-0003-key").await;
    let code = out["issued"][0]["otp"].as_str().unwrap().to_owned();
    let role = w
        .role("HR", json!([{ "domain": "hr_basic", "levels": ["edit"] }]))
        .await;
    let account = UserId::from_uuid(
        out["issued"][0]["account_id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap(),
    );
    w.grant(json!([grant_op(account, role, "TENANT", None, true)]))
        .await;
    assert!(matches!(
        redeem_at(&w, &code, Some("900308"), Duration::hours(25)).await,
        Err(ProvisioningError::InvalidBootstrapCredential)
    ));
    assert!(
        redeem_at(&w, &code, Some("900308"), Duration::hours(1))
            .await
            .is_ok()
    );
}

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
    for (sql, second) in [
        (
            "INSERT INTO policy_roles (org_id, id, role_key, display_name, status) SELECT org_id, $1, 'older', 'Older role', 'ACTIVE' FROM users WHERE id = $2",
            account,
        ),
        (
            "INSERT INTO user_role_assignments (org_id, user_id, role_id) SELECT org_id, id, $1 FROM users WHERE id = $2",
            account,
        ),
    ] {
        sqlx::query(sql)
            .bind(role)
            .bind(second)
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
    assert_eq!(code.expires_at, now + Duration::hours(4));
}

/// Nobody saw the codes of a press without an answer: the next one ends those, not the slips handed out before.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_no_answer_only_the_codes_of_that_press_are_replaced(pool: PgPool) {
    let mut w = world(pool).await;
    let handed = employee(&w, "Handed Out", Some("1990-03-07")).await;
    let unseen = employee(&w, "Unseen", Some("1990-03-07")).await;
    let list = json!([{ "employee_id": handed }, { "employee_id": unseen }]);
    send(&mut w, list.clone(), "logins-unseen-0001-key").await;
    sqlx::query(
        "UPDATE auth_bootstrap_credentials SET issued_at = issued_at - interval '1 hour' \
          WHERE user_id = (SELECT id FROM users WHERE employee_id = $1)",
    )
    .bind(handed)
    .execute(&w.owner)
    .await
    .unwrap();
    let (st, out) = send_renewing(&mut w, list, "logins-unseen-0002-key", Some("UNANSWERED")).await;
    assert_eq!(st, StatusCode::OK, "{out}");
    assert_eq!(out["issued"].as_array().unwrap().len(), 1, "{out}");
    assert_eq!(of(&out["issued"], unseen)["replaced"], json!(true));
    assert_eq!(of(&out["left_out"], handed)["reason"], "HAS_CODE");
}

/// Stopping an account and an exit share one sweep; opening the account again revives nothing.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_account_stopped_before_its_first_sign_in_loses_the_code_for_good(pool: PgPool) {
    let mut w = world(pool).await;
    let person = employee(&w, "Kim One", Some("1990-03-07")).await;
    let (_, out) = send(
        &mut w,
        json!([{ "employee_id": person }]),
        "logins-stopped-0001-key",
    )
    .await;
    let code = out["issued"][0]["otp"].as_str().unwrap();
    let account: Uuid = out["issued"][0]["account_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let mut tx = w.owner.begin().await.unwrap();
    console_platform_authz::access::exit::sweep_credentials_tx(
        &mut tx,
        OrgId::from_uuid(w.org),
        w.ops,
        UserId::from_uuid(account),
        &TraceContext::generate(),
        OffsetDateTime::now_utc(),
        "account_deactivated",
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(matches!(
        redeem(&w, code, Some("900307")).await,
        Err(ProvisioningError::InvalidBootstrapCredential)
    ));
}

/// The code is found only by a release that asks the birth date: one from before finds no such code.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_code_that_asks_more_is_not_kept_under_the_plain_hash(pool: PgPool) {
    let mut w = world(pool).await;
    let person = employee(&w, "Kim One", Some("1990-03-07")).await;
    let unborn = employee(&w, "No Birth Date", None).await;
    let list = json!([{ "employee_id": person }, { "employee_id": unborn }]);
    let (_, out) = send(&mut w, list, "logins-hashed-0001-key").await;
    for (id, plain) in [(person, 0_i64), (unborn, 1)] {
        let code = of(&out["issued"], id)["otp"].as_str().unwrap();
        let hash = BootstrapCredentialStore::default()
            .hash_otp_for_test(code)
            .unwrap();
        let found: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM auth_bootstrap_credentials WHERE token_hash = $1",
        )
        .bind(hash)
        .fetch_one(&w.owner)
        .await
        .unwrap();
        assert_eq!(found, plain, "{id}");
    }
}

/// A slip for somebody who starts soon can be handed out ahead: it says from when, and opens nothing before.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_slip_for_the_next_week_begins_on_the_first_working_day(pool: PgPool) {
    let mut w = world(pool).await;
    let soon = employee(&w, "Starts Soon", Some("1990-03-07")).await;
    let unborn = employee(&w, "Soon, No Birth Date", None).await;
    let later = employee(&w, "Starts Later", Some("1990-03-07")).await;
    for (id, days) in [(soon, 7), (unborn, 1), (later, 8)] {
        sqlx::query(
            "UPDATE employees SET employment_status = 'PRE_HIRE', hire_date = (entity_today() + $2)::text WHERE id = $1",
        )
        .bind(id)
        .bind(days)
        .execute(&w.owner)
        .await
        .unwrap();
    }
    let list =
        json!([{ "employee_id": soon }, { "employee_id": unborn }, { "employee_id": later }]);
    let (st, out) = send(&mut w, list, "logins-ahead-0001-key").await;
    assert_eq!(st, StatusCode::OK, "{out}");
    assert_eq!(of(&out["left_out"], later)["reason"], "NOT_STARTED");

    let today: OffsetDateTime =
        sqlx::query_scalar("SELECT entity_today()::timestamp AT TIME ZONE 'Asia/Seoul'")
            .fetch_one(&w.owner)
            .await
            .unwrap();
    let at = |row: &Value, key: &str| {
        OffsetDateTime::parse(
            row[key].as_str().unwrap(),
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap()
    };
    for (id, first, lives) in [(soon, 7, 7), (unborn, 1, 1)] {
        let row = of(&out["issued"], id);
        let first = today + Duration::days(first);
        assert_eq!(at(row, "starts_at"), first, "{row}");
        let end = first + Duration::days(lives);
        assert!(
            (at(row, "expires_at") - end).abs() < Duration::seconds(5),
            "{row}"
        );
    }

    let row = of(&out["issued"], soon);
    let code = row["otp"].as_str().unwrap();
    let starts = today + Duration::days(7) - OffsetDateTime::now_utc();
    for born in [None, Some("900307"), Some("900308")] {
        let early = redeem_at(&w, code, born, starts - Duration::minutes(1)).await;
        assert!(
            matches!(early, Err(ProvisioningError::CodeNotStarted(_))),
            "{born:?}"
        );
    }
    let opened = redeem_at(&w, code, Some("900307"), starts + Duration::minutes(1)).await;
    assert_eq!(json!(opened.unwrap()), row["account_id"]);
}

/// Two people press at the same time: one account, one living code.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_sheets_at_the_same_time_leave_one_account_and_one_code(pool: PgPool) {
    let mut w = world(pool).await;
    let person = employee(&w, "Kim One", Some("1990-03-07")).await;
    let role = w
        .role(
            "Access",
            json!([{ "domain": "access", "levels": ["edit"] }]),
        )
        .await;
    w.grant(json!([grant_op(w.hr, role, "TENANT", None, true)]))
        .await;
    let by_ops = json!({ "employees": [{ "employee_id": person }], "step_up": w.ops_key.step_up(&w.owner).await });
    let by_hr = json!({ "employees": [{ "employee_id": person }], "step_up": w.hr_key.step_up(&w.owner).await });
    let (a, b) = tokio::join!(
        call_idem(
            &w,
            Method::POST,
            PATH,
            w.ops,
            Some("logins-both-ops-0001-key"),
            Some(by_ops)
        ),
        call_idem(
            &w,
            Method::POST,
            PATH,
            w.hr,
            Some("logins-both-hr-00001-key"),
            Some(by_hr)
        ),
    );
    assert_eq!(
        (a.0, b.0),
        (StatusCode::OK, StatusCode::OK),
        "{} {}",
        a.1,
        b.1
    );
    let mut codes = [&a.1, &b.1].map(|out| out["issued"].as_array().unwrap().len());
    codes.sort_unstable();
    assert_eq!(codes, [0, 1], "the later sheet leaves the new code alone");
    let (accounts, open): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM users WHERE employee_id = $1), \
                (SELECT count(*) FROM auth_bootstrap_credentials c JOIN users u ON u.id = c.user_id \
                  WHERE u.employee_id = $1 AND c.revoked_at IS NULL)",
    )
    .bind(person)
    .fetch_one(&w.owner)
    .await
    .unwrap();
    assert_eq!((accounts, open), (1, 1));
}
