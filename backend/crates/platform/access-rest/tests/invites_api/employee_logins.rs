// SPDX-License-Identifier: LicenseRef-Proprietary
//! Logins for many employees at once (`POST /api/v1/access/invites/employees`).

use super::*;
use console_kernel_core::{OrgId, TraceContext};
use console_platform_provisioning::{BootstrapCredentialStore, ProvisioningError};
use time::{Duration, OffsetDateTime};

const PATH: &str = "/api/v1/access/invites/employees";

async fn employee(w: &World, name: &str, birth_date: Option<&str>) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, birth_date, employment_status, \
                source_filename, source_sheet, source_row, source_key) \
         VALUES ($1, 'Co', $2, $3::text::date, 'ACTIVE', 'test', 'test', 1, $2) RETURNING id",
    )
    .bind(w.org)
    .bind(name)
    .bind(birth_date)
    .fetch_one(&w.owner)
    .await
    .unwrap()
}

async fn account(w: &World, employee: Uuid, active: bool) -> UserId {
    UserId::from_uuid(
        sqlx::query_scalar(
            "INSERT INTO users (org_id, employee_id, display_name, is_active) \
             VALUES ($1, $2, 'Has an account', $3) RETURNING id",
        )
        .bind(w.org)
        .bind(employee)
        .bind(active)
        .fetch_one(&w.owner)
        .await
        .unwrap(),
    )
}

async fn send(w: &mut World, employees: Value, idem: &str) -> (StatusCode, Value) {
    send_renewing(w, employees, idem, None).await
}

async fn send_renewing(
    w: &mut World,
    employees: Value,
    idem: &str,
    renew: Option<&str>,
) -> (StatusCode, Value) {
    let step_up = w.ops_key.step_up(&w.owner).await;
    let mut body = json!({ "employees": employees, "step_up": step_up });
    if let Some(renew) = renew {
        body["renew"] = json!(renew);
    }
    call_idem(w, Method::POST, PATH, w.ops, Some(idem), Some(body)).await
}

async fn redeem(w: &World, code: &str, born: Option<&str>) -> Result<Uuid, ProvisioningError> {
    redeem_at(w, code, born, Duration::ZERO).await
}

async fn redeem_at(
    w: &World,
    code: &str,
    born: Option<&str>,
    later: Duration,
) -> Result<Uuid, ProvisioningError> {
    let mut tx = w.rt.begin().await.unwrap();
    let out = BootstrapCredentialStore::default()
        .redeem_otp_with_birth_date_in_tx(&mut tx, code, born, OffsetDateTime::now_utc() + later)
        .await;
    if matches!(out, Ok(_) | Err(ProvisioningError::WrongBirthDate)) {
        tx.commit().await.unwrap();
    }
    out.map(|r| r.user_id)
}

fn hours_left(row: &Value) -> i64 {
    let at = OffsetDateTime::parse(
        row["expires_at"].as_str().unwrap(),
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    (at - OffsetDateTime::now_utc() + Duration::minutes(1)).whole_hours()
}

fn of(list: &Value, employee: Uuid) -> &Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|row| row["employee_id"] == json!(employee))
        .unwrap_or_else(|| panic!("{employee} not in {list}"))
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn everybody_without_a_login_gets_one_and_the_others_come_back_with_why_not(pool: PgPool) {
    let mut w = world(pool).await;
    let born = employee(&w, "Kim One", Some("1990-03-07")).await;
    let twin = employee(&w, "Kim Two", Some("1991-01-02")).await;
    let unborn = employee(&w, "No Birth Date", None).await;
    let left = employee(&w, "Left", Some("1980-01-01")).await;
    let later = employee(&w, "Starts Later", Some("1980-01-01")).await;
    for (id, status) in [(left, "EXITED"), (later, "PRE_HIRE")] {
        sqlx::query("UPDATE employees SET employment_status = $2 WHERE id = $1")
            .bind(id)
            .bind(status)
            .execute(&w.owner)
            .await
            .unwrap();
    }
    let stopped = employee(&w, "Stopped", Some("1980-01-01")).await;
    account(&w, stopped, false).await;
    let manager = employee(&w, "Manager", Some("1980-01-01")).await;
    let manager_account = account(&w, manager, true).await;
    let role = w
        .role("HR", json!([{ "domain": "hr_basic", "levels": ["edit"] }]))
        .await;
    w.grant(json!([grant_op(
        manager_account,
        role,
        "TENANT",
        None,
        true
    )]))
    .await;
    let signed_in = employee(&w, "Signed In", Some("1980-01-01")).await;
    let signed_in_account = account(&w, signed_in, true).await;
    console_platform_test_support::soft_passkey::SoftKey::enroll(
        &w.owner,
        OrgId::from_uuid(w.org),
        signed_in_account,
    )
    .await;
    let nobody = Uuid::new_v4();

    let everybody = json!([
        { "employee_id": born, "sign_in_id": "kim" },
        { "employee_id": twin, "sign_in_id": "kim" },
        { "employee_id": unborn },
        { "employee_id": left }, { "employee_id": later }, { "employee_id": stopped },
        { "employee_id": manager }, { "employee_id": signed_in }, { "employee_id": nobody },
        { "employee_id": born, "sign_in_id": "kim" },
    ]);
    let (st, out) = send(&mut w, everybody, "employee-logins-0001").await;
    assert_eq!(st, StatusCode::OK, "{out}");
    let issued = &out["issued"];
    assert_eq!(issued.as_array().unwrap().len(), 3, "{out}");
    let slug = format!("acc-{}", &w.org.simple().to_string()[..12]);
    assert_eq!(of(issued, born)["sign_in_id"], format!("kim@{slug}"));
    assert_eq!(of(issued, twin)["sign_in_id"], format!("kim2@{slug}"));
    assert!(of(issued, unborn)["sign_in_id"].is_string());
    for (id, asks, hours) in [(born, true, 168), (twin, true, 168), (unborn, false, 24)] {
        let row = of(issued, id);
        assert_eq!(row["asks_birth_date"], json!(asks), "{row}");
        assert_eq!(hours_left(row), hours, "{row}");
        assert_eq!(row["replaced"], json!(false), "{row}");
    }
    for (id, why) in [
        (left, "LEFT"),
        (later, "NOT_STARTED"),
        (stopped, "STOPPED"),
        (manager, "HAS_ACCESS"),
        (signed_in, "SIGNED_IN"),
        (nobody, "NOT_FOUND"),
    ] {
        assert_eq!(of(&out["left_out"], id)["reason"], why, "{out}");
    }
    let row = of(&out["left_out"], signed_in);
    assert_eq!(row["account_id"], json!(signed_in_account), "{row}");
    assert!(row["signed_in_at"].is_string(), "{row}");
    assert_eq!(of(&out["left_out"], left)["signed_in_at"], Value::Null);

    // Every account and every code names who made the sheet.
    let (accounts, codes): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE action = 'user.create'), \
                count(*) FILTER (WHERE action = 'auth.bootstrap.issue') \
           FROM audit_events WHERE org_id = $1 AND actor = $2",
    )
    .bind(w.org)
    .bind(w.ops.as_uuid())
    .fetch_one(&w.owner)
    .await
    .unwrap();
    assert_eq!((accounts, codes), (3, 3));

    // The slip may be in somebody's hand already: the next sheet ends it only when asked to.
    let old = of(issued, born)["otp"].as_str().unwrap().to_owned();
    let list = json!([{ "employee_id": born, "sign_in_id": "other" }]);
    let (_, kept) = send(&mut w, list.clone(), "employee-logins-0002").await;
    assert_eq!(kept["issued"], json!([]), "{kept}");
    assert_eq!(of(&kept["left_out"], born)["reason"], "HAS_CODE", "{kept}");
    let (st, again) = send_renewing(&mut w, list, "employee-logins-0003", Some("ALL")).await;
    assert_eq!(st, StatusCode::OK, "{again}");
    let row = of(&again["issued"], born);
    assert_eq!(row["replaced"], json!(true));
    assert_eq!(
        row["sign_in_id"],
        format!("kim@{slug}"),
        "an account keeps its ID"
    );
    assert!(matches!(
        redeem(&w, &old, Some("900307")).await,
        Err(ProvisioningError::InvalidBootstrapCredential)
    ));
    let new = row["otp"].as_str().unwrap();
    assert!(redeem(&w, new, Some("900307")).await.is_ok());

    // No code stands anywhere but in the answer.
    let stored: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM command_outcomes WHERE org_id = $1 AND result::text LIKE '%' || $2 || '%') \
              + (SELECT count(*) FROM audit_events WHERE org_id = $1 AND to_jsonb(audit_events)::text LIKE '%' || $2 || '%')",
    )
    .bind(w.org)
    .bind(new)
    .fetch_one(&w.owner)
    .await
    .unwrap();
    assert_eq!(stored, 0);
}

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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_who_manages_accounts_with_a_fresh_passkey_makes_logins(pool: PgPool) {
    let mut w = world(pool).await;
    let person = employee(&w, "Kim One", Some("1990-03-07")).await;
    let list = json!([{ "employee_id": person }]);
    let step_up = w.hr_key.step_up(&w.owner).await;
    let body = json!({ "employees": list, "step_up": step_up });
    let (st, out) = call_idem(
        &w,
        Method::POST,
        PATH,
        w.hr,
        Some("logins-no-right-0001-key"),
        Some(body),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "{out}");
    let (st, out) = call_idem(
        &w,
        Method::POST,
        PATH,
        w.ops,
        Some("logins-no-passkey-0001-key"),
        Some(json!({ "employees": list })),
    )
    .await;
    assert!(st.is_client_error(), "{out}");
    let (st, _) = send(&mut w, json!([]), "logins-nobody-0001-key").await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    let made: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE employee_id = $1")
        .bind(person)
        .fetch_one(&w.owner)
        .await
        .unwrap();
    assert_eq!(made, 0);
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

/// The largest request in one transaction, far below the 30 seconds a request has.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_thousand_people_fit_one_request(pool: PgPool) {
    let mut w = world(pool).await;
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, birth_date, employment_status, \
                source_filename, source_sheet, source_row, source_key) \
         SELECT $1, 'Co', 'Person ' || n, '1990-03-07', 'ACTIVE', 'test', 'test', n, n::text \
           FROM generate_series(1, 1000) n RETURNING id",
    )
    .bind(w.org)
    .fetch_all(&w.owner)
    .await
    .unwrap();
    let everybody: Vec<Value> = ids
        .iter()
        .map(|id| json!({ "employee_id": id, "sign_in_id": "kim" }))
        .collect();
    let started = std::time::Instant::now();
    let (st, out) = send(&mut w, json!(everybody), "logins-thousand-0001-key").await;
    eprintln!("1000 logins: {:?}", started.elapsed());
    assert_eq!(st, StatusCode::OK);
    assert_eq!(out["issued"].as_array().unwrap().len(), 1000);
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
