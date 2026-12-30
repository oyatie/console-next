// SPDX-License-Identifier: LicenseRef-Proprietary
//! Logins for many employees at once (`POST /api/v1/access/invites/employees`).

use super::*;
use console_kernel_core::OrgId;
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

#[path = "employee_login_codes.rs"]
mod codes;
#[path = "employee_login_hired_again.rs"]
mod hired_again;
#[path = "employee_login_older_role.rs"]
mod older_role;
#[path = "employee_login_places.rs"]
mod places;
