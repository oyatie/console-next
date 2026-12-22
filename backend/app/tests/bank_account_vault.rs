// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The sealed salary account opens for a Bank export holder only through the governed reveal with
//! a bound passkey, whose access record names the field and never the number; every write needs a
//! passkey and is capped per hour for the writer and for the person, and two first entries for one
//! person do not both land; and a key rotation re-seals it in place under the active key without
//! changing what it opens to.
#[path = "support/bank_entered.rs"]
mod entered;
#[path = "../../crates/payroll/rest/tests/support/toggled_harness.rs"]
mod harness;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "support/bank_step_up.rs"]
mod step_up;

use std::collections::BTreeSet;
use std::sync::Arc;

use base64::Engine as _;
use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::bank_account::transfer;
use console_hr_adapter_postgres::rrn::{FieldRevealRequest, RevealField, reveal_binding};
use console_hr_domain::import::rrn_value::RrnVault;
use console_kernel_core::{AuditCommandContext, BranchScope, OrgId, UserId};
use console_platform_auth::{MobilePasskeyStepUpBinding, MobileStepUpActionKind};
use console_platform_authz::{Principal, Role};
use console_platform_crypto::TenantDekMode;
use console_platform_db::tenant_keys::PgTenantKeyStore;
use console_platform_db::{command_context, command_outcomes};
use console_platform_test_support::soft_passkey::passkey_service;
use entered::{employee_user, entered, input, keyring, principal, vault};
use harness::Harness;
use serde_json::json;
use sha2::{Digest as _, Sha256};
use sqlx::PgPool;

/// The vault the server runs: sealing under the tenant's own data key, provisioned on first use.
fn tenant_vault(rt: &PgPool) -> Arc<dyn RrnVault> {
    let hmac = base64::engine::general_purpose::STANDARD.encode([9u8; 32]);
    let ring = keyring("k1", &[("k1", 0x51)]);
    let vault = console_app::EnvRrnVault::from_owned_values(Some(ring), None, None, Some(hmac))
        .unwrap()
        .unwrap();
    let keys = Arc::new(PgTenantKeyStore::new(TenantDekMode::Active));
    Arc::new(vault.with_tenant_keys(rt.clone(), keys))
}

/// `work` as a served request runs it: one admitted command and its claimed attempt, whose ledger
/// row every audited transaction of the request locks. Bounded, so a request that waits on itself fails here.
async fn in_command<T>(
    rt: &PgPool,
    org: OrgId,
    actor: UserId,
    work: impl std::future::Future<Output = T>,
) -> T {
    let key = uuid::Uuid::new_v4().to_string();
    let reserved = command_outcomes::reserve(
        rt,
        org,
        actor,
        key,
        "PUT /bank-account".into(),
        b"fixture".to_vec(),
        json!({}),
    )
    .await
    .unwrap();
    let command_outcomes::Reservation::Fresh(id) = reserved else {
        panic!("a fresh command");
    };
    let token = command_outcomes::execution::claim(rt, org, id)
        .await
        .unwrap();
    let mut context = AuditCommandContext::for_actor(Some(actor));
    context.command_id = Some(id);
    context.org_id = Some(org);
    let bounded = tokio::time::timeout(std::time::Duration::from_secs(20), work);
    command_context::scope_execution(context, token, bounded)
        .await
        .expect("the request waited on its own command")
}

// rls-arming: ok owner counts the tenant's data keys.
async fn data_keys(h: &Harness) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM tenant_encryption_keys WHERE org_id = $1")
        .bind(h.org.as_uuid())
        .fetch_one(&h.pool)
        .await
        .unwrap()
}

// rls-arming: ok owner counts the tenant's key provisioning records.
async fn provisioned(h: &Harness) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'platform.tenant_key.provision'",
    )
        .bind(h.org.as_uuid())
        .fetch_one(&h.pool)
        .await
        .unwrap()
}

/// Resolving the tenant's keys may provision its data key, an audited write: a caller the write
/// refuses anyway, without the Bank grant or with no employee of their own, never gets that far.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_refused_account_write_provisions_no_data_key(pool: PgPool) {
    let rt = console_platform_test_support::runtime_role_pool(&pool).await;
    let h = Harness::new(pool, "bank-refused-key").await;
    let outsider = h.user("no-bank-grant").await;
    let (_, employee) = h.run_with_line("APPROVED", outsider).await;
    let passkeys = passkey_service();
    let hr = HrService::new(rt.clone()).with_rrn_vault(Some(tenant_vault(&rt)));
    let proof = step_up::Keys::new()
        .write(&h.pool, h.org, outsider, employee, step_up::ENTRY)
        .await;
    let entry = hr.record_bank_account(
        principal(h.org, outsider),
        employee,
        input(proof, json!(null)),
        Some(&passkeys),
    );
    let refused = in_command(&rt, h.org, outsider, entry).await.unwrap_err();
    assert_eq!(refused.status, http::StatusCode::FORBIDDEN, "{refused:?}");
    let own = Principal::new(
        outsider,
        h.org,
        BTreeSet::from([Role::Member]),
        BranchScope::All,
    );
    let change = serde_json::from_value(json!({ "bank_account": {
        "bank_code": "088", "bank_name": "Synthetic Bank", "account_number": "110-123-456789",
        "holder_name": "Kim Synthetic", "step_up": null } }))
    .unwrap();
    let entry = hr.update_me_profile(own, change, Some(&passkeys));
    let refused = in_command(&rt, h.org, outsider, entry).await.unwrap_err();
    assert_eq!(refused.status, http::StatusCode::FORBIDDEN, "{refused:?}");
    assert_eq!(
        (data_keys(&h).await, provisioned(&h).await),
        (0, 0),
        "no data key and no provisioning record"
    );
}

/// A tenant's first salary account, entered by HR or by the employee, provisions the tenant's data
/// key on the way: that key is resolved before the write's transaction takes the command, or the
/// request waits on itself until the server gives up.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_first_account_of_a_tenant_with_no_data_key_is_written_within_its_request(
    pool: PgPool,
) {
    let rt = console_platform_test_support::runtime_role_pool(&pool).await;
    // HR enters the account.
    let h = Harness::new(pool.clone(), "bank-first-hr").await;
    assert_eq!(data_keys(&h).await, 0);
    let hr_user = h.user("bank-hr").await;
    pay_view::grant_bank_levels(&h.pool, h.org, hr_user, &["view", "edit"]).await;
    let (_, employee) = h.run_with_line("APPROVED", hr_user).await;
    let passkeys = passkey_service();
    let hr = HrService::new(rt.clone()).with_rrn_vault(Some(tenant_vault(&rt)));
    let proof = step_up::Keys::new()
        .write(&h.pool, h.org, hr_user, employee, step_up::ENTRY)
        .await;
    let entry = hr.record_bank_account(
        principal(h.org, hr_user),
        employee,
        input(proof, json!(null)),
        Some(&passkeys),
    );
    in_command(&rt, h.org, hr_user, entry).await.unwrap();
    assert!(data_keys(&h).await > 0, "the tenant's data key sealed it");

    // The employee enters their own.
    let h = Harness::new(pool, "bank-first-self").await;
    let (_, employee) = h.run_with_line("APPROVED", h.user("bank-run").await).await;
    let me = h.user("bank-self").await;
    // rls-arming: ok owner links the employee's account before requests use console_rt.
    sqlx::query("UPDATE users SET employee_id = $2 WHERE id = $1")
        .bind(me.as_uuid())
        .bind(employee)
        .execute(&h.pool)
        .await
        .unwrap();
    let hr = HrService::new(rt.clone()).with_rrn_vault(Some(tenant_vault(&rt)));
    let proof = step_up::Keys::new()
        .write(&h.pool, h.org, me, employee, step_up::ENTRY)
        .await;
    let own = Principal::new(me, h.org, BTreeSet::from([Role::Member]), BranchScope::All);
    let change = serde_json::from_value(json!({ "bank_account": {
        "bank_code": "088", "bank_name": "Synthetic Bank", "account_number": "110-123-456789",
        "holder_name": "Kim Synthetic", "step_up": proof } }))
    .unwrap();
    let entry = hr.update_me_profile(own, change, Some(&passkeys));
    in_command(&rt, h.org, me, entry).await.unwrap();
    assert!(data_keys(&h).await > 0, "the tenant's data key sealed it");
}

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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bank_export_holder_opens_the_number_with_a_bound_passkey_and_the_record_names_only_the_field(
    pool: PgPool,
) {
    let h = Harness::new(pool, "bank-reveal").await;
    let vault = vault(keyring("k1", &[("k1", 0x51)]));
    let (hr, hr_user, employee) = entered(&h, vault.clone()).await;
    let passkeys = passkey_service();
    let mut keys = step_up::Keys::new();
    let mut reveal = async || {
        let binding = reveal_binding(
            employee,
            RevealField::BankAccount.as_str(),
            "IDENTITY_VERIFICATION",
        );
        let proof = keys.assert(&h.pool, h.org, hr_user, binding).await;
        hr.reveal_field(
            principal(h.org, hr_user),
            employee,
            FieldRevealRequest {
                field: RevealField::BankAccount,
                reason_code: "IDENTITY_VERIFICATION".into(),
                note: None,
                step_up: Some(proof),
            },
            Some(vault.as_ref()),
            Some(&passkeys),
        )
        .await
    };
    // Viewing and entering the account is not taking its number away: that is what the file needs.
    let refused = reveal().await.unwrap_err();
    assert_eq!(refused.status.as_u16(), 403, "{refused:?}");
    pay_view::grant_bank_levels(&h.pool, h.org, hr_user, &["export"]).await;
    let revealed = reveal().await.unwrap();
    assert_eq!(revealed.value, json!("110123456789"));
    let record: serde_json::Value = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id = $1 AND action = 'employee.field_reveal'",
    )
    .bind(h.org.as_uuid())
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(record["field"], "BANK_ACCOUNT", "{record}");
    assert!(!record.to_string().contains("456789"), "{record}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_key_rotation_reseals_the_account_in_place_and_it_opens_the_same(pool: PgPool) {
    let h = Harness::new(pool, "bank-rotate").await;
    let old = vault(keyring("k1", &[("k1", 0x51)]));
    let (_, _, employee) = entered(&h, old).await;
    let kek = || async {
        sqlx::query_scalar::<_, String>(
            "SELECT kek_id FROM employee_bank_accounts WHERE employee_id = $1",
        )
        .bind(employee)
        .fetch_one(&h.pool)
        .await
        .unwrap()
    };
    let before = kek().await;
    let rotated = vault(keyring("k2", &[("k1", 0x51), ("k2", 0x52)]));
    let rt = console_platform_test_support::runtime_role_pool(&h.pool).await;
    let hr = HrService::new(rt.clone()).with_rrn_vault(Some(rotated.clone()));
    let stats = hr
        .reseal_rrn_envelopes_in_org(h.org, rotated.clone(), 10, 5)
        .await
        .unwrap();
    assert_eq!(stats.bank_accounts_updated, 1);
    let after = kek().await;
    assert_ne!(before, after, "the row is sealed under the active key now");
    // The rotated row opens to the same number, and a second pass has nothing left to do.
    let opened = console_platform_db::with_org_conn::<_, _, console_hr_adapter_postgres::HrError>(
        &rt,
        h.org,
        move |tx| {
            Box::pin(async move { transfer::sealed_for(tx, *h.org.as_uuid(), &[employee]).await })
        },
    )
    .await
    .unwrap();
    let tenant = transfer::TenantVault::resolve(Some(&rotated), *h.org.as_uuid()).await;
    let opened = transfer::open_all(tenant.as_ref(), *h.org.as_uuid(), opened).unwrap();
    assert_eq!(opened[0].number.digits(), "110123456789");
    let again = hr
        .reseal_rrn_envelopes_in_org(h.org, rotated, 10, 5)
        .await
        .unwrap();
    assert_eq!(again.bank_accounts_updated, 0);
}
