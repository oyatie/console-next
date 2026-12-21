// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The employee is told when their salary account changes, reports a change they did not make,
//! corrects it, and opens their own number with a bound passkey; each write is on the access record.
#[path = "support/bank_entered.rs"]
mod entered;
#[path = "../../crates/payroll/rest/tests/support/toggled_harness.rs"]
mod harness;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "support/bank_step_up.rs"]
mod step_up;

use std::collections::BTreeSet;

use console_hr_adapter_postgres::rrn::reveal_binding;
use console_kernel_core::{BranchScope, UserId};
use console_platform_authz::{Principal, Role};
use console_platform_test_support::soft_passkey::passkey_service;
use entered::{entered, keyring, vault};
use harness::Harness;
use serde_json::json;
use sqlx::PgPool;

/// The employee's own account, linked to the employee record.
// rls-arming: ok owner links the employee's account before requests use console_rt.
async fn employee_user(h: &Harness, employee: uuid::Uuid) -> UserId {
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

async fn notices(h: &Harness, user: UserId, body: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE recipient_user_id = $1 AND body = $2",
    )
    .bind(user.as_uuid())
    .bind(body)
    .fetch_one(&h.pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_employee_is_told_reports_a_change_corrects_it_and_opens_their_own_number(
    pool: PgPool,
) {
    let h = Harness::new(pool, "bank-self").await;
    let vault = vault(keyring("k1", &[("k1", 0x51)]));
    let (hr, _, employee) = entered(&h, vault.clone()).await;
    let me = employee_user(&h, employee).await;
    // The employee's account joined after HR's entry: the notice went to the accounts linked then.
    let mut keys = step_up::Keys::new();
    let passkeys = passkey_service();
    let own = || Principal::new(me, h.org, BTreeSet::from([Role::Member]), BranchScope::All);
    let write = |change: serde_json::Value| {
        serde_json::from_value(json!({ "bank_account": change })).unwrap()
    };

    // A confirmation names the account the employee saw: one HR replaced since is refused.
    let stale = json!("2000-01-01T00:00:00Z");
    let proof = keys.write(&h.pool, h.org, me, employee).await;
    let refused = hr
        .update_me_profile(
            own(),
            write(json!({"confirm": true, "step_up": proof, "expected_recorded_at": stale})),
            Some(&passkeys),
        )
        .await
        .unwrap_err();
    assert_eq!(
        (refused.status.as_u16(), refused.code),
        (409, "bank_account_changed")
    );

    // Report: the confirmation is taken back, so payroll holds the pay where confirmation is required.
    let proof = keys.write(&h.pool, h.org, me, employee).await;
    let profile = hr
        .update_me_profile(
            own(),
            write(json!({"confirm": true, "step_up": proof, "expected_recorded_at": entered::seen(&h, employee).await})),
            Some(&passkeys),
        )
        .await
        .unwrap();
    assert!(profile.bank_account.unwrap().confirmed);
    let proof = keys.write(&h.pool, h.org, me, employee).await;
    let profile = hr
        .update_me_profile(
            own(),
            write(json!({"report": true, "step_up": proof, "expected_recorded_at": entered::seen(&h, employee).await})),
            Some(&passkeys),
        )
        .await
        .unwrap();
    assert!(!profile.bank_account.unwrap().confirmed);

    // Correct: the employee's own number, confirmed at once, and every account of theirs is told.
    let proof = keys.write(&h.pool, h.org, me, employee).await;
    let corrected = json!({"bank_code": "090", "bank_name": "Synthetic Bank", "account_number": "3333-01-1234567",
                           "holder_name": "Kim Synthetic", "step_up": proof,
                           "expected_recorded_at": entered::seen(&h, employee).await});
    let profile = hr
        .update_me_profile(own(), write(corrected), Some(&passkeys))
        .await
        .unwrap();
    let account = profile.bank_account.unwrap();
    assert_eq!(
        (account.account_last4.as_str(), account.confirmed),
        ("4567", true)
    );
    assert_eq!(
        notices(&h, me, "employee.bank_account.changed_by_self.v1").await,
        1
    );

    // Reveal: the employee opens their own number with a passkey bound to the self reveal.
    let binding = reveal_binding(employee, "SELF_REVEAL", "BANK_ACCOUNT");
    let proof = keys.assert_json(&h.pool, h.org, me, binding).await;
    let request =
        serde_json::from_value(json!({ "field": "BANK_ACCOUNT", "step_up": proof })).unwrap();
    let revealed = hr
        .reveal_me_profile_field(own(), request, Some(&passkeys))
        .await
        .unwrap();
    assert_eq!(revealed.value, json!("3333011234567"));
    let record: serde_json::Value = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id = $1 AND action = 'employee.self_reveal'",
    )
    .bind(h.org.as_uuid())
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(record["field"], "BANK_ACCOUNT", "{record}");
    let writes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'employee.bank_account_record' \
           AND after_snap->>'operation' IN ('self_confirm', 'self_report', 'self_replace')",
    )
    .bind(h.org.as_uuid())
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(
        writes, 3,
        "each of the employee's writes is on the access record"
    );
}
