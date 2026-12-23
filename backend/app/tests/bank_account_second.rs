// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! An account HR entered for an employee with no account of their own is confirmed by a second
//! holder of the Bank grant: never the one who entered it, on any account of theirs, only for the
//! account they saw, and never in place of an employee who can confirm it themselves.
#[path = "support/bank_entered.rs"]
mod entered;
#[path = "../../crates/payroll/rest/tests/support/toggled_harness.rs"]
mod harness;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "../../test-support/person_fixtures.rs"]
mod person_fixtures;
#[path = "support/bank_step_up.rs"]
mod step_up;

use console_hr_adapter_postgres::bank_account::SecondConfirm;
use console_platform_test_support::soft_passkey::passkey_service;
use entered::{entered, keyring, principal, seen, vault};
use harness::Harness;
use serde_json::json;
use sqlx::PgPool;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_second_bank_holder_confirms_an_unlinked_employees_account(pool: PgPool) {
    let h = Harness::new(pool, "bank-second").await;
    let (hr, entered_by, employee) = entered(&h, vault(keyring("k1", &[("k1", 0x51)]))).await;
    let second = h.user("bank-hr-2").await;
    pay_view::grant_bank_levels(&h.pool, h.org, second, &["view", "edit"]).await;
    let mut keys = step_up::Keys::new();
    let passkeys = passkey_service();
    let mut confirm = async |by, version: serde_json::Value| {
        let proof = keys.write(&h.pool, h.org, by, employee, "CONFIRM").await;
        let body: SecondConfirm =
            serde_json::from_value(json!({ "expected_recorded_at": version, "step_up": proof }))
                .unwrap();
        hr.confirm_bank_account(principal(h.org, by), employee, body, Some(&passkeys))
            .await
    };
    let refused = |r: Result<_, console_hr_adapter_postgres::HrError>| {
        let e = r.unwrap_err();
        (e.status.as_u16(), e.code)
    };

    // Each account must be linked to its person, or the two people cannot be told apart.
    let status = |by| hr.bank_account_status(principal(h.org, by), employee);
    let version = seen(&h, employee).await;
    assert!(!status(second).await.unwrap().can_confirm);
    assert_eq!(
        refused(confirm(second, version.clone()).await),
        (403, "bank_account_identity_unbound")
    );
    let (_, enterer) = person_fixtures::bind_user_to_distinct_person(&h.pool, entered_by).await;
    person_fixtures::bind_user_to_distinct_person(&h.pool, second).await;

    // Only a second person may confirm, on none of the enterer's accounts, and only the account
    // they saw.
    let alias = h.user("bank-hr-alias").await;
    pay_view::grant_bank_levels(&h.pool, h.org, alias, &["view", "edit"]).await;
    person_fixtures::bind_user_to_person(&h.pool, alias, enterer).await;
    for by in [entered_by, alias] {
        assert!(!status(by).await.unwrap().can_confirm);
        assert_eq!(
            refused(confirm(by, version.clone()).await),
            (403, "bank_account_second_person_required")
        );
    }
    assert!(status(second).await.unwrap().can_confirm);
    assert_eq!(
        refused(confirm(second, json!("2000-01-01T00:00:00Z")).await),
        (409, "bank_account_changed")
    );

    // An employee with an account of their own confirms it themselves.
    let staff = h.user("staff").await;
    // rls-arming: ok owner links, then unlinks, an account to the employee.
    let link = |to: Option<uuid::Uuid>| {
        sqlx::query("UPDATE users SET employee_id = $2 WHERE id = $1")
            .bind(staff.as_uuid())
            .bind(to)
    };
    link(Some(employee)).execute(&h.pool).await.unwrap();
    assert_eq!(
        refused(confirm(second, version.clone()).await),
        (409, "bank_account_confirm_by_employee")
    );
    link(None).execute(&h.pool).await.unwrap();

    let confirmed = confirm(second, version).await.unwrap();
    assert!(confirmed.account.unwrap().confirmed_at.is_some());
    let record: serde_json::Value = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id = $1 AND action = 'employee.bank_account_record' \
           AND after_snap->>'operation' = 'second_confirm'",
    )
    .bind(h.org.as_uuid())
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(record["field"], "BANK_ACCOUNT", "{record}");
}
