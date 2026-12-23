// SPDX-License-Identifier: LicenseRef-Proprietary
//! A salary account on file as the sealed store keeps it, for tests that need one on file
//! rather than a seal that opens: its envelope bytes are placeholders, and its masked
//! columns read Synthetic Bank, last four 6789.

use sqlx::PgPool;
use uuid::Uuid;

/// Records `employee`'s account as entered by HR (`by`), confirmed by `by` when `confirmed`.
/// Runs as the owner pool, before requests use the runtime role.
pub async fn seed_bank_account(
    owner_pool: &PgPool,
    org: Uuid,
    employee: Uuid,
    by: Uuid,
    confirmed: bool,
) {
    // rls-arming: ok owner seeds the sealed account before requests use console_rt.
    sqlx::query(
        "INSERT INTO employee_bank_accounts (org_id, employee_id, bank_code, bank_name, account_last4, \
           holder_name, ciphertext, nonce, dek_wrapped, dek_nonce, key_version, alg_id, kek_id, msg_id, \
           commitment_tag, source, recorded_by, confirmed_by, confirmed_at) \
         VALUES ($1, $2, '088', 'Synthetic Bank', '6789', 'Kim Synthetic', decode(repeat('ab', 32), 'hex'), \
                 decode(repeat('01', 12), 'hex'), decode(repeat('02', 40), 'hex'), ''::bytea, 3, \
                 'aws-esdk-v2-aes256-gcm-hkdf-sha256-kwp', 'test-kek', decode(repeat('03', 32), 'hex'), \
                 decode(repeat('04', 32), 'hex'), 'HR', $3, CASE WHEN $4 THEN $3 END, \
                 CASE WHEN $4 THEN now() END)",
    )
    .bind(org)
    .bind(employee)
    .bind(by)
    .bind(confirmed)
    .execute(owner_pool)
    .await
    .expect("seed a sealed salary account");
}
