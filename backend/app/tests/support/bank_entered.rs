// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, dead_code)]
//! A sealing vault, and a salary account HR entered with a bound passkey, for the account tests.

use std::collections::BTreeSet;
use std::sync::Arc;

use base64::Engine as _;
use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::bank_account::BankAccountInput;
use console_hr_domain::import::rrn_value::RrnVault;
use console_kernel_core::{BranchScope, OrgId, UserId};
use console_platform_authz::{Principal, Role};
use console_platform_test_support::soft_passkey::passkey_service;
use serde_json::json;

use crate::harness::Harness;
use crate::{pay_view, step_up};

pub fn keyring(active: &str, keys: &[(&str, u8)]) -> String {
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

pub fn vault(ring: String) -> Arc<dyn RrnVault> {
    let hmac = base64::engine::general_purpose::STANDARD.encode([9u8; 32]);
    Arc::new(
        console_app::EnvRrnVault::from_owned_values(Some(ring), None, None, Some(hmac))
            .unwrap()
            .unwrap(),
    )
}

pub fn principal(org: OrgId, user: UserId) -> Principal {
    Principal::new(
        user,
        org,
        BTreeSet::from([Role::Executive]),
        BranchScope::All,
    )
}

pub async fn entered(h: &Harness, vault: Arc<dyn RrnVault>) -> (HrService, UserId, uuid::Uuid) {
    let hr_user = h.user("bank-hr").await;
    pay_view::grant_bank_levels(&h.pool, h.org, hr_user, &["view", "edit"]).await;
    let (_, employee) = h.run_with_line("APPROVED", hr_user).await;
    let rt = console_platform_test_support::runtime_role_pool(&h.pool).await;
    let hr = HrService::new(rt).with_rrn_vault(Some(vault));
    let proof = step_up::Keys::new()
        .write(&h.pool, h.org, hr_user, employee, step_up::ENTRY)
        .await;
    hr.record_bank_account(
        principal(h.org, hr_user),
        employee,
        input(proof, json!(null)),
        Some(&passkey_service()),
    )
    .await
    .unwrap();
    (hr, hr_user, employee)
}

/// An entry with a passkey, naming the version of the account the writer saw (`seen`).
pub fn input(step_up: serde_json::Value, seen: serde_json::Value) -> BankAccountInput {
    serde_json::from_value(json!({
        "bank_code": "088", "bank_name": "Synthetic Bank", "account_number": "110-123-456789", "holder_name": "Kim Synthetic",
        "step_up": step_up, "expected_recorded_at": seen,
    }))
    .unwrap()
}

/// The version of `employee`'s account on file, as a writer names it: its `recorded_at`, or null.
// rls-arming: ok owner reads the version the writer saw.
pub async fn seen(h: &Harness, employee: uuid::Uuid) -> serde_json::Value {
    let at: Option<time::OffsetDateTime> =
        sqlx::query_scalar("SELECT recorded_at FROM employee_bank_accounts WHERE employee_id = $1")
            .bind(employee)
            .fetch_optional(&h.pool)
            .await
            .unwrap();
    json!(at.map(|at| {
        at.format(&time::format_description::well_known::Rfc3339)
            .unwrap()
    }))
}

/// The employee's own account, linked to the employee record.
// rls-arming: ok owner links the employee's account before requests use console_rt.
pub async fn employee_user(h: &Harness, employee: uuid::Uuid) -> UserId {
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
