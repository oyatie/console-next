// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The sealed salary account opens for a Bank view holder only through the governed reveal with
//! a bound passkey, whose access record names the field and never the number; and a key rotation
//! re-seals it in place under the active key without changing what it opens to.
#[path = "../../crates/payroll/rest/tests/support/toggled_harness.rs"]
mod harness;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;

use std::collections::BTreeSet;
use std::sync::Arc;

use base64::Engine as _;
use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::bank_account::BankAccountInput;
use console_hr_adapter_postgres::rrn::{FieldRevealRequest, RevealField, reveal_binding};
use console_hr_domain::import::rrn_value::RrnVault;
use console_kernel_core::{BranchScope, OrgId, UserId};
use console_platform_auth::{MobilePasskeyStepUpAssertion, MobilePasskeyStepUpEnvelope};
use console_platform_authz::{Principal, Role};
use console_platform_test_support::soft_passkey::{SoftKey, passkey_service};
use harness::Harness;
use serde_json::json;
use sqlx::PgPool;

fn keyring(active: &str, keys: &[(&str, u8)]) -> String {
    let b64 = |byte: u8| base64::engine::general_purpose::STANDARD.encode([byte; 32]);
    let entries: Vec<String> = keys
        .iter()
        .map(|(id, byte)| format!(r#""{id}":"{}""#, b64(*byte)))
        .collect();
    format!(
        r#"{{"active":"{active}","keys":{{{}}}}}"#,
        entries.join(",")
    )
}

fn vault(ring: String) -> Arc<dyn RrnVault> {
    let hmac = base64::engine::general_purpose::STANDARD.encode([9u8; 32]);
    Arc::new(
        console_app::EnvRrnVault::from_owned_values(Some(ring), None, None, Some(hmac))
            .unwrap()
            .unwrap(),
    )
}

fn principal(org: OrgId, user: UserId) -> Principal {
    Principal::new(
        user,
        org,
        BTreeSet::from([Role::Executive]),
        BranchScope::All,
    )
}

async fn entered(h: &Harness, vault: Arc<dyn RrnVault>) -> (HrService, UserId, uuid::Uuid) {
    let hr_user = h.user("bank-hr").await;
    pay_view::grant_bank_levels(&h.pool, h.org, hr_user, &["view", "edit"]).await;
    let (_, employee) = h.run_with_line("APPROVED", hr_user).await;
    let rt = console_platform_test_support::runtime_role_pool(&h.pool).await;
    let hr = HrService::new(rt).with_rrn_vault(Some(vault));
    let input: BankAccountInput = serde_json::from_value(json!({
        "bank_code": "088", "bank_name": "Synthetic Bank", "account_number": "110-123-456789", "holder_name": "Kim Synthetic",
    }))
    .unwrap();
    hr.record_bank_account(principal(h.org, hr_user), employee, input)
        .await
        .unwrap();
    (hr, hr_user, employee)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bank_view_holder_opens_the_number_with_a_bound_passkey_and_the_record_names_only_the_field(
    pool: PgPool,
) {
    let h = Harness::new(pool, "bank-reveal").await;
    let vault = vault(keyring("k1", &[("k1", 0x51)]));
    let (hr, hr_user, employee) = entered(&h, vault.clone()).await;
    let mut key = SoftKey::enroll(&h.pool, h.org, hr_user).await;
    let passkeys = passkey_service();
    let binding = reveal_binding(
        employee,
        RevealField::BankAccount.as_str(),
        "IDENTITY_VERIFICATION",
    );
    let start = passkeys
        .start_mobile_step_up(&h.pool, *hr_user.as_uuid(), binding.clone())
        .await
        .unwrap();
    let mut challenge = serde_json::to_value(start.challenge).unwrap();
    challenge["publicKey"]["allowCredentials"] =
        json!([{ "type": "public-key", "id": key.credential_id() }]);
    let revealed = hr
        .reveal_field(
            principal(h.org, hr_user),
            employee,
            FieldRevealRequest {
                field: RevealField::BankAccount,
                reason_code: "IDENTITY_VERIFICATION".into(),
                note: None,
                step_up: Some(MobilePasskeyStepUpEnvelope {
                    binding,
                    assertion: MobilePasskeyStepUpAssertion {
                        ceremony_id: start.ceremony_id,
                        credential: serde_json::from_value(key.assert(&challenge).unwrap())
                            .unwrap(),
                    },
                }),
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
