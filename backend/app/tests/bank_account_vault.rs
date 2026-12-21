// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The sealed salary account opens for a Bank view holder only through the governed reveal with
//! a bound passkey, whose access record names the field and never the number; every write needs a
//! passkey and is capped per hour for the writer and for the person; and a key rotation re-seals it
//! in place under the active key without changing what it opens to.
#[path = "support/bank_entered.rs"]
mod entered;
#[path = "../../crates/payroll/rest/tests/support/toggled_harness.rs"]
mod harness;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "support/bank_step_up.rs"]
mod step_up;

use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::rrn::{FieldRevealRequest, RevealField, reveal_binding};
use console_platform_test_support::soft_passkey::passkey_service;
use entered::{entered, input, keyring, principal, vault};
use harness::Harness;
use serde_json::json;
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
        let proof = keys.write(&h.pool, h.org, hr_user, employee).await;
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
        let proof = keys.write(&h.pool, h.org, writer, employee).await;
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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bank_view_holder_opens_the_number_with_a_bound_passkey_and_the_record_names_only_the_field(
    pool: PgPool,
) {
    let h = Harness::new(pool, "bank-reveal").await;
    let vault = vault(keyring("k1", &[("k1", 0x51)]));
    let (hr, hr_user, employee) = entered(&h, vault.clone()).await;
    let passkeys = passkey_service();
    let binding = reveal_binding(
        employee,
        RevealField::BankAccount.as_str(),
        "IDENTITY_VERIFICATION",
    );
    let proof = step_up::Keys::new()
        .assert(&h.pool, h.org, hr_user, binding)
        .await;
    let revealed = hr
        .reveal_field(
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
        .unwrap();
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
            Box::pin(async move {
                console_hr_adapter_postgres::bank_account::transfer::sealed_for(
                    tx,
                    *h.org.as_uuid(),
                    &[employee],
                )
                .await
            })
        },
    )
    .await
    .unwrap();
    let opened = console_hr_adapter_postgres::bank_account::transfer::open_all(
        Some(&rotated),
        *h.org.as_uuid(),
        opened,
    )
    .await
    .unwrap();
    assert_eq!(opened[0].number.digits(), "110123456789");
    let again = hr
        .reseal_rrn_envelopes_in_org(h.org, rotated, 10, 5)
        .await
        .unwrap();
    assert_eq!(again.bank_accounts_updated, 0);
}
