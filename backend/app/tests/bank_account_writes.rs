// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Every salary account write needs a passkey bound to what it does, and is capped per hour for
//! the writer and for the person; two writers' first entries for one person do not both land.
#[path = "support/bank_entered.rs"]
mod entered;
#[path = "../../crates/payroll/rest/tests/support/toggled_harness.rs"]
mod harness;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "support/bank_step_up.rs"]
mod step_up;

use std::collections::BTreeSet;

use console_kernel_core::{BranchScope, UserId};
use console_platform_auth::{MobilePasskeyStepUpBinding, MobileStepUpActionKind};
use console_platform_authz::{Principal, Role};
use console_platform_test_support::soft_passkey::passkey_service;
use entered::{employee_user, entered, input, keyring, principal, vault};
use harness::Harness;
use serde_json::json;
use sha2::{Digest as _, Sha256};
use sqlx::PgPool;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn account_writes_are_capped_per_writer_and_per_person(pool: PgPool) {
    let h = Harness::new(pool, "bank-rate").await;
    let vault = vault(keyring("k1", &[("k1", 0x51)]));
    let (hr, hr_user, employee) = entered(&h, vault).await;
    // rls-arming: ok owner lowers the tenant's hourly cap before requests use console_rt.
    sqlx::query(
        "INSERT INTO tenant_setting_overrides (org_id, key, value, effective_from, set_by, reason_code, direction, onboarding_exempt) \
         VALUES ($1, 'privacy.reveal_rate_per_hour', to_jsonb(5), now(), $2, 'policy_update', 'tighten', true)",
    )
    .bind(h.org.as_uuid())
    .bind(hr_user.as_uuid())
    .execute(&h.pool)
    .await
    .unwrap();
    let mut keys = step_up::Keys::new();
    let passkeys = passkey_service();
    // Four more writes fill the hour of five, for the writer and for the person alike.
    for _ in 0..4 {
        let proof = keys
            .write(&h.pool, h.org, hr_user, employee, step_up::ENTRY)
            .await;
        hr.record_bank_account(
            principal(h.org, hr_user),
            employee,
            input(proof, entered::seen(&h, employee).await),
            Some(&passkeys),
        )
        .await
        .unwrap();
    }
    // The writer has used their hour, and so has the person: another writer is refused too.
    let other = h.user("bank-hr-2").await;
    pay_view::grant_bank_levels(&h.pool, h.org, other, &["view", "edit"]).await;
    for writer in [hr_user, other] {
        let proof = keys
            .write(&h.pool, h.org, writer, employee, step_up::ENTRY)
            .await;
        let refused = hr
            .record_bank_account(
                principal(h.org, writer),
                employee,
                input(proof, entered::seen(&h, employee).await),
                Some(&passkeys),
            )
            .await
            .unwrap_err();
        assert_eq!(
            (refused.status.as_u16(), refused.code),
            (429, "bank_account_rate_limited")
        );
    }
    let history: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM employee_bank_account_history WHERE employee_id = $1",
    )
    .bind(employee)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(
        history, 4,
        "only the writes inside the cap replaced the account"
    );
}

/// A write's passkey is bound to what it does: an entry to its bank code and the number's last
/// four digits, a confirmation or a report to that act. A proof of one is refused for another.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_passkey_proves_only_the_write_it_was_bound_to(pool: PgPool) {
    let h = Harness::new(pool, "bank-binding").await;
    let (hr, hr_user, employee) = entered(&h, vault(keyring("k1", &[("k1", 0x51)]))).await;
    let me = employee_user(&h, employee).await;
    let passkeys = passkey_service();
    let mut keys = step_up::Keys::new();
    let bound = |operation: &str| {
        let text = format!("BANK_ACCOUNT:{operation}:{employee}");
        MobilePasskeyStepUpBinding::bound(
            MobileStepUpActionKind::PiiRecord,
            employee,
            hex::encode(Sha256::digest(text.as_bytes())),
        )
    };
    let mut record = async |operation: &str| {
        let proof = keys
            .assert_json(&h.pool, h.org, hr_user, bound(operation))
            .await;
        let seen = entered::seen(&h, employee).await;
        hr.record_bank_account(
            principal(h.org, hr_user),
            employee,
            input(proof, seen),
            Some(&passkeys),
        )
        .await
    };
    // The entry is bank 088, number ending 6789.
    for operation in ["RECORD:088:0000", "RECORD:004:6789", "CONFIRM", "REPORT"] {
        let refused = record(operation).await.unwrap_err();
        assert_eq!(refused.code, "passkey_step_up_failed", "{operation}");
    }
    record("RECORD:088:6789").await.unwrap();

    let own = Principal::new(me, h.org, BTreeSet::from([Role::Member]), BranchScope::All);
    let mut report = async |operation: &str| {
        let proof = keys.assert_json(&h.pool, h.org, me, bound(operation)).await;
        let seen = entered::seen(&h, employee).await;
        let change = json!({"bank_account": {"report": true, "step_up": proof, "expected_recorded_at": seen}});
        hr.update_me_profile(
            own.clone(),
            serde_json::from_value(change).unwrap(),
            Some(&passkeys),
        )
        .await
    };
    let refused = report("CONFIRM").await.unwrap_err();
    assert_eq!(refused.code, "passkey_step_up_failed");
    report("REPORT").await.unwrap();
}

/// A writer's hour is their own: one who filled it across five people is refused a sixth, while
/// another writer still enters that person's account.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_writer_is_capped_across_people(pool: PgPool) {
    let h = Harness::new(pool, "bank-rate-writer").await;
    let (hr, hr_user, _) = entered(&h, vault(keyring("k1", &[("k1", 0x51)]))).await;
    // rls-arming: ok owner lowers the tenant's hourly cap before requests use console_rt.
    sqlx::query(
        "INSERT INTO tenant_setting_overrides (org_id, key, value, effective_from, set_by, reason_code, direction, onboarding_exempt) \
         VALUES ($1, 'privacy.reveal_rate_per_hour', to_jsonb(5), now(), $2, 'policy_update', 'tighten', true)",
    )
    .bind(h.org.as_uuid())
    .bind(hr_user.as_uuid())
    .execute(&h.pool)
    .await
    .unwrap();
    let other = h.user("bank-hr-2").await;
    pay_view::grant_bank_levels(&h.pool, h.org, other, &["view", "edit"]).await;
    let mut keys = step_up::Keys::new();
    let passkeys = passkey_service();
    let mut people = Vec::new();
    for _ in 0..5 {
        people.push(h.run_with_line("APPROVED", hr_user).await.1);
    }
    let mut first_entry = async |writer: UserId, employee: uuid::Uuid| {
        let proof = keys
            .write(&h.pool, h.org, writer, employee, step_up::ENTRY)
            .await;
        hr.record_bank_account(
            principal(h.org, writer),
            employee,
            input(proof, json!(null)),
            Some(&passkeys),
        )
        .await
    };
    // The entry `entered` made, and four more, fill the writer's hour of five.
    for &employee in &people[..4] {
        first_entry(hr_user, employee).await.unwrap();
    }
    let refused = first_entry(hr_user, people[4]).await.unwrap_err();
    assert_eq!(
        (refused.status.as_u16(), refused.code),
        (429, "bank_account_rate_limited")
    );
    first_entry(other, people[4]).await.unwrap();
}

/// Two writers' first entries for one person at once: the second waits for the first and is
/// refused as stale, rather than replacing an account its writer never saw.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_first_entries_for_one_person_do_not_both_land(pool: PgPool) {
    let h = Harness::new(pool, "bank-first-race").await;
    let (hr, hr_user, entered_for) = entered(&h, vault(keyring("k1", &[("k1", 0x51)]))).await;
    let (_, employee) = h.run_with_line("APPROVED", hr_user).await;
    // The second writer is another person: one writer's own requests already run in turn.
    let second_writer = h.user("bank-hr-2").await;
    pay_view::grant_bank_levels(&h.pool, h.org, second_writer, &["view", "edit"]).await;
    // rls-arming: ok owner makes the first entry as HR's does: the person's row, then the account.
    let mut first = h.pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM employees WHERE id = $1 FOR UPDATE")
        .bind(employee)
        .execute(&mut *first)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employee_bank_accounts \
         SELECT (jsonb_populate_record(NULL::employee_bank_accounts, \
                   to_jsonb(b) || jsonb_build_object('employee_id', $2::uuid))).* \
           FROM employee_bank_accounts b WHERE b.employee_id = $1",
    )
    .bind(entered_for)
    .bind(employee)
    .execute(&mut *first)
    .await
    .unwrap();
    let proof = step_up::Keys::new()
        .write(&h.pool, h.org, second_writer, employee, step_up::ENTRY)
        .await;
    let second = tokio::spawn(async move {
        hr.record_bank_account(
            principal(h.org, second_writer),
            employee,
            input(proof, json!(null)),
            Some(&passkey_service()),
        )
        .await
    });
    let mut waited = false;
    for _ in 0..100 {
        // rls-arming: ok owner watches the server's activity.
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity \
              WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(&h.pool)
        .await
        .unwrap();
        if waiting > 0 {
            waited = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    first.commit().await.unwrap();
    assert!(waited, "the second entry waits for the first");
    let refused = second.await.unwrap().unwrap_err();
    assert_eq!(
        (refused.status.as_u16(), refused.code),
        (409, "bank_account_changed")
    );
}
