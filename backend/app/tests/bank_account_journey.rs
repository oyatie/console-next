// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A salary account from HR's entry to the bank's file: HR enters it under the Bank grant, the
//! employee confirms it in their profile, and the approved run's transfer file pays into it. The
//! number is in that file and nowhere else: no database column, audit row, notification, log
//! line, preview or error holds it. A scoped holder never reads, writes or reveals an account
//! outside their grant.
#[path = "../../crates/payroll/rest/tests/support/toggled_harness.rs"]
mod harness;
#[allow(dead_code)] // The shared fixture also narrows grants, which these tests do not.
#[path = "../../test-support/org_change_scope.rs"]
mod org_scope;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "support/bank_step_up.rs"]
mod step_up;

use std::collections::BTreeSet;
use std::io::Write;
use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use base64::Engine as _;
use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::bank_account::BankAccountInput;
use console_hr_adapter_postgres::rrn::{FieldRevealRequest, RevealField};
use console_hr_domain::import::rrn_value::RrnVault;
use console_kernel_core::{BranchScope, OrgId, UserId};
use console_platform_authz::{Principal, Role};
use harness::Harness;
use http::{Request, StatusCode, header};
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

const DIGITS: &str = "110123456789";
const WRITTEN: &str = "110-123-456789";

#[derive(Clone, Default)]
struct LogSink(Arc<Mutex<Vec<u8>>>);
impl Write for LogSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogSink {
    type Writer = Self;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// The vault the server runs: each tenant's numbers sealed under its own data key, provisioned
/// on the tenant's first account.
fn vault(rt: &PgPool) -> Arc<dyn RrnVault> {
    let key = base64::engine::general_purpose::STANDARD.encode([7u8; 32]);
    let ring = format!(r#"{{"active":"k1","keys":{{"k1":"{key}"}}}}"#);
    let vault = console_app::EnvRrnVault::from_owned_values(Some(ring), None, None, Some(key))
        .unwrap()
        .unwrap();
    let keys = Arc::new(console_platform_db::tenant_keys::PgTenantKeyStore::new(
        console_platform_crypto::TenantDekMode::Active,
    ));
    Arc::new(vault.with_tenant_keys(rt.clone(), keys))
}

fn principal(org: OrgId, user: UserId, role: Role) -> Principal {
    Principal::new(user, org, BTreeSet::from([role]), BranchScope::All)
}

fn account(number: &str, step_up: serde_json::Value) -> BankAccountInput {
    serde_json::from_value(json!({
        "bank_code": "088", "bank_name": "Synthetic Bank", "account_number": number, "holder_name": "Kim Synthetic",
        "step_up": step_up,
    }))
    .unwrap()
}

/// The employee's own account, linked to the employee record.
// rls-arming: ok owner links the employee's account before requests use console_rt.
async fn employee_user(h: &Harness, employee: Uuid) -> UserId {
    let user = console_platform_test_support::seed_active_user(
        &h.pool,
        *h.org.as_uuid(),
        "MEMBER",
        "Kim Synthetic",
    )
    .await;
    sqlx::query("UPDATE users SET employee_id = $2 WHERE id = $1")
        .bind(user.as_uuid())
        .bind(employee)
        .execute(&h.pool)
        .await
        .unwrap();
    user
}

// rls-arming: ok owner seeds the calculation before requests use console_rt.
async fn calculate(h: &Harness, run: Uuid, net: i64) {
    sqlx::query(
        "INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, deductions, \
         total_deductions_won, net_won, tax_table_version) \
         SELECT org_id, run_id, id, 1, $2 + 300000, '[]', 300000, $2, 'NTS-2026' FROM payroll_draft_lines WHERE run_id = $1",
    )
    .bind(run)
    .bind(net)
    .execute(&h.pool)
    .await
    .unwrap();
}

/// One request to `app` as `who`, the principal the authenticated layer would attach.
async fn as_principal(
    app: axum::Router,
    who: Principal,
    method: &str,
    uri: &str,
    body: &str,
) -> (StatusCode, String) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap();
    let response = app
        .layer(axum::Extension(who))
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

async fn raw_get(app: &axum::Router, token: &str, uri: &str) -> (StatusCode, Vec<u8>) {
    let request = Request::builder()
        .method("GET")
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (status, bytes.to_vec())
}

/// Every text, json and bytea cell of every table that holds `needle` in plain text.
// rls-arming: ok the owner pool scans every tenant's rows on purpose.
async fn cells_holding(pool: &PgPool, needle: &str) -> Vec<String> {
    let columns: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT c.table_name::text, c.column_name::text, c.data_type::text FROM information_schema.columns c \
           JOIN information_schema.tables t ON t.table_schema = c.table_schema AND t.table_name = c.table_name \
          WHERE c.table_schema = 'public' AND t.table_type = 'BASE TABLE' \
            AND c.data_type IN ('text', 'character varying', 'json', 'jsonb', 'bytea', 'ARRAY')",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut found = Vec::new();
    for (table, column, kind) in columns {
        let predicate = if kind == "bytea" {
            format!("position(convert_to($1, 'UTF8') in \"{column}\") > 0")
        } else {
            format!("\"{column}\"::text LIKE '%' || $1 || '%'")
        };
        let hit: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT EXISTS (SELECT 1 FROM \"{table}\" WHERE {predicate})"
        )))
        .bind(needle)
        .fetch_one(pool)
        .await
        .unwrap();
        if hit {
            found.push(format!("{table}.{column}"));
        }
    }
    found
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn hr_enters_the_employee_confirms_and_only_the_transfer_file_carries_the_number(
    pool: PgPool,
) {
    let h = Harness::new(pool, "bank-journey").await;
    let hr_user = h.user("payroll-hr").await;
    pay_view::grant_pay_levels(&h.pool, h.org, hr_user, &["view", "edit", "export"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, hr_user, &["view", "edit", "export"]).await;
    let (run, employee) = h.run_with_line("APPROVED", hr_user).await;
    calculate(&h, run, 2_000_000).await;
    let me = employee_user(&h, employee).await;
    let rt = console_platform_test_support::runtime_role_pool(&h.pool).await;
    let vault = vault(&rt);
    let hr = HrService::new(rt).with_rrn_vault(Some(vault.clone()));
    let sink = LogSink::default();
    let _logs = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(sink.clone())
            .finish(),
    );

    // HR enters it over HTTP: the answer is the bank and last four digits, unconfirmed. A body the
    // framework cannot read (a number sent as a JSON number) is refused without being echoed.
    let mut keys = step_up::Keys::new();
    let passkeys = console_platform_test_support::soft_passkey::passkey_service();
    let hr_routes =
        console_hr_rest::identity::router(hr.clone(), Some(vault.clone()), Some(passkeys.clone()));
    let path = format!("/api/v1/employees/{employee}/bank-account");
    let hr_user_principal = || principal(h.org, hr_user, Role::Executive);
    let (status, body) = as_principal(
        hr_routes.clone(),
        hr_user_principal(),
        "PUT",
        &path,
        &format!(r#"{{"bank_code":"088","bank_name":"Synthetic Bank","account_number":{DIGITS},"holder_name":"Kim Synthetic"}}"#),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert!(
        body.contains("bank_account_invalid") && !body.contains(DIGITS),
        "{body}"
    );
    // Without a fresh passkey bound to this person the write is refused, and nothing is stored.
    let mut entry = json!({"bank_code": "088", "bank_name": "Synthetic Bank", "account_number": WRITTEN, "holder_name": "Kim Synthetic"});
    let (status, body) = as_principal(
        hr_routes.clone(),
        hr_user_principal(),
        "PUT",
        &path,
        &entry.to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert!(
        body.contains("step_up_required") && !body.contains(DIGITS),
        "{body}"
    );
    entry["step_up"] = keys
        .write(&h.pool, h.org, hr_user, employee, step_up::ENTRY)
        .await;
    let (status, body) = as_principal(
        hr_routes.clone(),
        hr_user_principal(),
        "PUT",
        &path,
        &entry.to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let entered: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        (
            entered["account"]["account_last4"].as_str(),
            entered["account"]["confirmed_at"].as_str()
        ),
        (Some("6789"), None),
        "{body}"
    );
    assert!(!body.contains(DIGITS) && !body.contains(WRITTEN), "{body}");
    let told: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE recipient_user_id = $1 AND body = 'employee.bank_account.changed_by_hr.v1'",
    )
    .bind(me.as_uuid())
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(told, 1, "the employee is told");

    // A reveal without a passkey is refused before any value is read.
    let refused = hr
        .reveal_field(
            principal(h.org, hr_user, Role::Executive),
            employee,
            serde_json::from_value::<FieldRevealRequest>(
                json!({"field": "BANK_ACCOUNT", "reason_code": "IDENTITY_VERIFICATION"}),
            )
            .unwrap(),
            Some(vault.as_ref()),
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, "step_up_required");
    assert_eq!(RevealField::BankAccount.as_str(), "BANK_ACCOUNT");

    // The employee confirms it as it stands, over HTTP.
    let me_routes = console_hr_rest::me_profile::router(hr.clone(), Some(passkeys.clone()));
    let mut confirm = json!({"bank_account": {"confirm": true, "step_up": keys.write(&h.pool, h.org, me, employee, "CONFIRM").await}});
    confirm["bank_account"]["expected_recorded_at"] = entered["account"]["recorded_at"].clone();
    let (status, body) = as_principal(
        me_routes,
        principal(h.org, me, Role::Member),
        "PATCH",
        "/api/v1/me/profile",
        &confirm.to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let own: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        (
            own["bank_account"]["confirmed"].as_bool(),
            own["bank_account"]["account_last4"].as_str()
        ),
        (Some(true), Some("6789")),
        "{body}"
    );

    // Payroll requires confirmation, and pays the confirmed account: the preview shows the last
    // four digits, the file the number.
    sqlx::query(
        "INSERT INTO tenant_setting_overrides (org_id, key, value, effective_from, set_by, reason_code, direction, onboarding_exempt) \
         VALUES ($1, 'payroll.bank_transfer.require_confirmation', to_jsonb(true), now(), $2, 'policy_update', 'tighten', true)",
    )
    .bind(h.org.as_uuid())
    .bind(hr_user.as_uuid())
    .execute(&h.pool)
    .await
    .unwrap();
    let app = h
        .app_with_vault(&["payroll-exports"], Some(vault.clone()))
        .await;
    let token = h.token(hr_user).await;
    let base = format!("/api/v1/payroll/runs/{run}/bank-transfer-export?export_purpose=payout");
    let (status, preview) = raw_get(&app, &token, &base).await;
    assert_eq!(status, StatusCode::OK);
    let preview_text = String::from_utf8(preview).unwrap();
    assert!(
        preview_text.contains("\"account_last4\":\"6789\""),
        "{preview_text}"
    );
    let (status, file) = raw_get(&app, &token, &format!("{base}&format=csv")).await;
    assert_eq!(status, StatusCode::OK);
    let file = String::from_utf8(file).unwrap();
    let row = file.lines().nth(1).unwrap();
    assert!(
        row.starts_with(&format!(
            "088,{DIGITS},Kim Synthetic,2000000,PAYROLL-2026-11,"
        )),
        "{file}"
    );

    // Nowhere else: no cell of any table, no log line, no preview.
    for needle in [DIGITS, WRITTEN, "123456789"] {
        assert_eq!(
            cells_holding(&h.pool, needle).await,
            Vec::<String>::new(),
            "{needle}"
        );
        assert!(!preview_text.contains(needle), "{needle} in the preview");
        let logs = String::from_utf8(sink.0.lock().unwrap().clone()).unwrap();
        assert!(!logs.contains(needle), "{needle} in the logs");
    }
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action IN \
         ('employee.bank_account_record', 'payroll_run.bank_transfer.export', 'employee.self_profile_update')",
    )
    .bind(h.org.as_uuid())
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(
        audited, 5,
        "the entry, the confirmation (its access record and the profile write) and both exports are audited"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_malformed_number_is_refused_with_its_field_and_never_echoed(pool: PgPool) {
    let h = Harness::new(pool, "bank-refusal").await;
    let hr_user = h.user("bank-hr").await;
    pay_view::grant_bank_levels(&h.pool, h.org, hr_user, &["view", "edit"]).await;
    let (_, employee) = h.run_with_line("APPROVED", hr_user).await;
    let rt = console_platform_test_support::runtime_role_pool(&h.pool).await;
    let hr = HrService::new(rt.clone()).with_rrn_vault(Some(vault(&rt)));
    let mut keys = step_up::Keys::new();
    let passkeys = console_platform_test_support::soft_passkey::passkey_service();
    for bad in ["1101234567890123456", "110-123-45678x", "1.10123456789E+11"] {
        let proof = keys
            .write(&h.pool, h.org, hr_user, employee, step_up::ENTRY)
            .await;
        let error = hr
            .record_bank_account(
                principal(h.org, hr_user, Role::Executive),
                employee,
                account(bad, proof),
                Some(&passkeys),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "account_number_invalid", "{bad}");
        assert_eq!(error.errors.as_ref().unwrap()[0].field, "account_number");
        assert!(!error.message.contains(bad));
    }
    // An employee with nothing on file has nothing to confirm.
    let me = employee_user(&h, employee).await;
    let proof = keys.write(&h.pool, h.org, me, employee, "CONFIRM").await;
    let refused = hr
        .update_me_profile(
            principal(h.org, me, Role::Member),
            serde_json::from_value(json!({"bank_account": {"confirm": true, "step_up": proof}}))
                .unwrap(),
            Some(&passkeys),
        )
        .await
        .unwrap_err();
    assert_eq!(
        (refused.status.as_u16(), refused.code),
        (422, "bank_account_missing")
    );
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM employee_bank_accounts WHERE org_id = $1")
            .bind(h.org.as_uuid())
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(rows, 0, "nothing was written");
}

/// A department placed at a workplace, and an employee in it.
// rls-arming: ok owner seeds the department and its employee before requests use console_rt.
async fn placed_employee(h: &Harness, owner: UserId, name: &str) -> (Uuid, Uuid) {
    let (department, _) = org_scope::department(&h.pool, *h.org.as_uuid(), owner).await;
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, employee_number, employment_status, org_unit_id, \
         source_filename, source_sheet, source_row, source_key) \
         VALUES ($1, 'Synthetic Co.', $2, 'E-' || substr(gen_random_uuid()::text, 1, 8), 'ACTIVE', $3, \
                 'seed.xlsx', 'S1', 1, gen_random_uuid()::text) RETURNING id",
    )
    .bind(h.org.as_uuid())
    .bind(name)
    .bind(department)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    (department, employee)
}

/// `account` holds bank view and edit over `department` only.
// rls-arming: ok owner seeds the department grant before requests use console_rt.
async fn bank_grant_in(h: &Harness, account: UserId, department: Uuid, by: UserId) {
    let role = Uuid::new_v4();
    for sql in [
        "INSERT INTO access_roles (org_id, id, name_ko, status, version, created_by) VALUES ($1, $2, 'bank', 'ACTIVE', 1, $3)",
        "INSERT INTO access_role_versions (org_id, role_id, version, name_ko, status, change_mode, created_by) VALUES ($1, $2, 1, 'bank', 'ACTIVE', 'SETUP', $3)",
    ] {
        sqlx::query(sql)
            .bind(h.org.as_uuid())
            .bind(role)
            .bind(by.as_uuid())
            .execute(&h.pool)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO access_role_lines (org_id, role_id, version, domain, levels) VALUES ($1, $2, 1, 'bank', ARRAY['view', 'edit'])")
        .bind(h.org.as_uuid())
        .bind(role)
        .execute(&h.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO access_grants (org_id, account_id, role_id, scope_kind, org_unit_id, valid_from, effective_in_setup, \
         change_mode, reason_code, granted_by) VALUES ($1, $2, $3, 'DEPARTMENT', $4, now() - interval '1 day', true, 'SETUP', 'TEST', $5)",
    )
    .bind(h.org.as_uuid())
    .bind(account.as_uuid())
    .bind(role)
    .bind(department)
    .bind(by.as_uuid())
    .execute(&h.pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_holder_never_reads_writes_or_reveals_an_account_outside_it(pool: PgPool) {
    let h = Harness::new(pool, "bank-scope").await;
    let owner = h.user("tenant-bank").await;
    pay_view::grant_bank_levels(&h.pool, h.org, owner, &["view", "edit"]).await;
    let (sales, own) = placed_employee(&h, owner, "Sales").await;
    let (_, other) = placed_employee(&h, owner, "Finance").await;
    let scoped = h.user("sales-bank").await;
    bank_grant_in(&h, scoped, sales, owner).await;
    let rt = console_platform_test_support::runtime_role_pool(&h.pool).await;
    let hr = HrService::new(rt.clone()).with_rrn_vault(Some(vault(&rt)));
    let tenant = principal(h.org, owner, Role::Executive);
    let mine = || principal(h.org, scoped, Role::Executive);
    let mut keys = step_up::Keys::new();
    let passkeys = console_platform_test_support::soft_passkey::passkey_service();
    let proof = keys
        .write(&h.pool, h.org, owner, other, step_up::ENTRY)
        .await;
    hr.record_bank_account(tenant, other, account(WRITTEN, proof), Some(&passkeys))
        .await
        .unwrap();

    // Inside the grant: read and write.
    let entry = account(
        "004-12-3456789",
        keys.write(&h.pool, h.org, scoped, own, step_up::ENTRY)
            .await,
    );
    let status = hr
        .record_bank_account(mine(), own, entry, Some(&passkeys))
        .await
        .unwrap();
    assert_eq!(status.account.unwrap().account_last4, "6789");
    assert!(hr.bank_account_status(mine(), own).await.unwrap().can_edit);

    // Outside it: the same refusal as for no such person, and nothing written or read.
    for result in [
        hr.bank_account_status(mine(), other).await.map(drop),
        hr.bank_account_status(mine(), Uuid::new_v4())
            .await
            .map(drop),
        hr.record_bank_account(
            mine(),
            other,
            account("333-33-3333333", serde_json::Value::Null),
            Some(&passkeys),
        )
        .await
        .map(drop),
        hr.reveal_field(
            mine(),
            other,
            serde_json::from_value(
                json!({"field": "BANK_ACCOUNT", "reason_code": "IDENTITY_VERIFICATION"}),
            )
            .unwrap(),
            None,
            None,
        )
        .await
        .map(drop),
    ] {
        assert_eq!(result.unwrap_err().code, "out_of_scope");
    }
    let replaced: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM employee_bank_account_history WHERE employee_id = $1",
    )
    .bind(other)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    let last4: String = sqlx::query_scalar(
        "SELECT account_last4 FROM employee_bank_accounts WHERE employee_id = $1",
    )
    .bind(other)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!((replaced, last4.as_str()), (0, "6789"));
}
