// SPDX-License-Identifier: LicenseRef-Proprietary
//! An employee's own profile save beside an import that records their registration number.
use std::collections::BTreeSet;

use console_kernel_core::BranchScope;
use console_platform_authz::{Principal, Role};
use console_platform_test_support::overlap::overlap;
use console_platform_test_support::seed_active_user;
use console_platform_test_support::soft_passkey::passkey_service;
use serde_json::json;
use sqlx::PgPool;

use crate::harness::{decisions, importer};
use crate::setup_holds::staged;

#[path = "../../../../../app/tests/support/bank_step_up.rs"]
mod step_up;

/// The save has the person's row before it writes their salary account. The import has recorded
/// the number, which refers to the person, before it asks for the row: the save asks for no more.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_salary_account_and_a_registration_number_are_both_recorded(pool: PgPool) {
    let mut i = importer(pool).await;
    i.add_identity = false;
    let file = [["Synthetic Four", "S-4", "REGULAR", ""]];
    let run = staged(&i, &file).await;
    let digest = i.dry_run(run, decisions()).await.dry_run_digest;
    i.apply(run, &digest).await.unwrap();
    let (employee, ..) = i.person("Synthetic Four").await;
    let org = i.f.principal.org_id;
    let me = seed_active_user(&i.owner, i.org(), "MEMBER", "Synthetic Four").await;
    for statement in [
        "DELETE FROM employee_rrn WHERE employee_id = $1 AND $2::uuid IS NOT NULL",
        "UPDATE users SET employee_id = $1 WHERE id = $2",
        "INSERT INTO employee_bank_accounts (org_id, employee_id, bank_code, bank_name, account_last4, \
           holder_name, ciphertext, nonce, dek_wrapped, dek_nonce, key_version, alg_id, kek_id, msg_id, \
           commitment_tag, source, recorded_by) \
         SELECT org_id, $1, '088', 'Synthetic Bank', '6789', 'Synthetic Four', \
           decode(repeat('ab', 32), 'hex'), decode(repeat('01', 12), 'hex'), \
           decode(repeat('02', 40), 'hex'), ''::bytea, 3, 'aws-esdk-v2-aes256-gcm-hkdf-sha256-kwp', \
           'test-kek', decode(repeat('03', 32), 'hex'), decode(repeat('04', 32), 'hex'), 'HR', id \
         FROM users WHERE id = $2",
    ] {
        sqlx::query(statement)
            .bind(employee)
            .bind(me.as_uuid())
            .execute(&i.owner)
            .await
            .unwrap();
    }
    let run = staged(&i, &file).await;
    let digest = i.dry_run(run, decisions()).await.dry_run_digest;
    let seen: String = sqlx::query_scalar(
        "SELECT to_jsonb(recorded_at) #>> '{}' FROM employee_bank_accounts WHERE employee_id = $1",
    )
    .bind(employee)
    .fetch_one(&i.owner)
    .await
    .unwrap();
    let proof = step_up::Keys::new()
        .write(&i.owner, org, me, employee, "REPORT")
        .await;
    let body = json!({"phone": "010-9999-8888",
        "bank_account": {"report": true, "step_up": proof, "expected_recorded_at": seen}});
    let own = Principal::new(me, org, BTreeSet::from([Role::Member]), BranchScope::All);
    let passkeys = passkey_service();
    let save =
        i.f.hr
            .update_me_profile(own, serde_json::from_value(body).unwrap(), Some(&passkeys));
    // The save records the phone's change between the person's row and the salary account.
    let mut corrections = i.owner.begin().await.unwrap();
    sqlx::query("LOCK TABLE employee_corrections IN SHARE MODE")
        .execute(corrections.as_mut())
        .await
        .unwrap();
    let beside = overlap(
        &i.owner,
        corrections,
        Box::pin(save),
        Box::pin(i.apply(run, &digest)),
    )
    .await;
    assert!(beside.overlapped && !beside.meanwhile);
    beside.first.unwrap();
    beside.second.unwrap();
    let recorded = "SELECT count(*) FROM employee_rrn WHERE org_id = $1";
    assert_eq!(i.count(recorded).await, 1);
}
