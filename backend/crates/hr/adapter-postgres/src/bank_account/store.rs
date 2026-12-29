// SPDX-License-Identifier: LicenseRef-Proprietary
//! The account rows. A replacement moves the old account's bank and last four digits to history
//! and updates the sealed row in place; the readiness flag payroll reads follows the account.
use console_hr_domain::personal::bank_account::SealedAccount;
use console_kernel_core::KernelError;
use console_refdata_domain::bank::check;
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{CheckedAccount, MaskedAccount};
use crate::HrError;

const MASKED: &str = "SELECT bank_code, bank_name, account_last4, holder_name, source, recorded_at, confirmed_at \
                      FROM employee_bank_accounts WHERE org_id = $1 AND employee_id = $2";

pub(super) async fn masked(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
) -> Result<Option<MaskedAccount>, HrError> {
    let row = sqlx::query(MASKED)
        .bind(org)
        .bind(employee)
        .fetch_optional(tx.as_mut())
        .await?;
    row.map(|r| -> Result<MaskedAccount, HrError> {
        let (bank_code, bank_name): (String, String) =
            (r.try_get("bank_code")?, r.try_get("bank_name")?);
        Ok(MaskedAccount {
            doubt: check(&bank_code, &bank_name),
            bank_code,
            bank_name,
            account_last4: r.try_get("account_last4")?,
            holder_name: r.try_get("holder_name")?,
            source: r.try_get("source")?,
            recorded_at: r.try_get("recorded_at")?,
            confirmed_at: r.try_get("confirmed_at")?,
        })
    })
    .transpose()
}

pub(crate) fn sealed_from_row(r: &sqlx::postgres::PgRow) -> Result<SealedAccount, sqlx::Error> {
    Ok(SealedAccount {
        ciphertext: r.try_get("ciphertext")?,
        nonce: r.try_get("nonce")?,
        dek_wrapped: r.try_get("dek_wrapped")?,
        dek_nonce: r.try_get("dek_nonce")?,
        key_version: r.try_get("key_version")?,
        alg_id: r.try_get("alg_id")?,
        kek_id: r.try_get("kek_id")?,
        msg_id: r.try_get("msg_id")?,
        commitment_tag: r.try_get("commitment_tag")?,
    })
}

/// Who writes and how: `HR` leaves the account unconfirmed, `SELF` confirms it as it is written.
pub(super) struct Writer {
    pub org: Uuid,
    pub employee: Uuid,
    pub actor: Uuid,
    pub source: &'static str,
}

/// Replace (or first record) the employee's account; returns whether one was replaced.
pub(super) async fn replace(
    tx: &mut Transaction<'_, Postgres>,
    w: &Writer,
    account: &CheckedAccount,
    sealed: &SealedAccount,
) -> Result<bool, HrError> {
    let replaced = sqlx::query(
        "INSERT INTO employee_bank_account_history \
           (org_id, employee_id, bank_code, bank_name, account_last4, source, recorded_by, recorded_at, \
            confirmed_at, replaced_by) \
         SELECT org_id, employee_id, bank_code, bank_name, account_last4, source, recorded_by, recorded_at, \
                confirmed_at, $3 \
           FROM employee_bank_accounts WHERE org_id = $1 AND employee_id = $2 FOR UPDATE",
    )
    .bind(w.org)
    .bind(w.employee)
    .bind(w.actor)
    .execute(tx.as_mut())
    .await?
    .rows_affected()
        > 0;
    let confirmed_by = (w.source == "SELF").then_some(w.actor);
    sqlx::query(
        "INSERT INTO employee_bank_accounts \
           (org_id, employee_id, bank_code, bank_name, account_last4, holder_name, ciphertext, nonce, \
            dek_wrapped, dek_nonce, key_version, alg_id, kek_id, msg_id, commitment_tag, source, \
            recorded_by, recorded_at, confirmed_by, confirmed_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, now(), \
                 $18, CASE WHEN $18::uuid IS NULL THEN NULL ELSE now() END) \
         ON CONFLICT (org_id, employee_id) DO UPDATE SET \
           bank_code = EXCLUDED.bank_code, bank_name = EXCLUDED.bank_name, \
           account_last4 = EXCLUDED.account_last4, holder_name = EXCLUDED.holder_name, \
           ciphertext = EXCLUDED.ciphertext, nonce = EXCLUDED.nonce, dek_wrapped = EXCLUDED.dek_wrapped, \
           dek_nonce = EXCLUDED.dek_nonce, key_version = EXCLUDED.key_version, alg_id = EXCLUDED.alg_id, \
           kek_id = EXCLUDED.kek_id, msg_id = EXCLUDED.msg_id, commitment_tag = EXCLUDED.commitment_tag, \
           source = EXCLUDED.source, import_run_id = NULL, recorded_by = EXCLUDED.recorded_by, \
           recorded_at = EXCLUDED.recorded_at, confirmed_by = EXCLUDED.confirmed_by, \
           confirmed_at = EXCLUDED.confirmed_at, reported_at = NULL",
    )
    .bind(w.org)
    .bind(w.employee)
    .bind(&account.bank_code)
    .bind(&account.bank_name)
    .bind(account.number.last4())
    .bind(&account.holder_name)
    .bind(&sealed.ciphertext)
    .bind(&sealed.nonce)
    .bind(&sealed.dek_wrapped)
    .bind(&sealed.dek_nonce)
    .bind(sealed.key_version)
    .bind(&sealed.alg_id)
    .bind(&sealed.kek_id)
    .bind(&sealed.msg_id)
    .bind(&sealed.commitment_tag)
    .bind(w.source)
    .bind(w.actor)
    .bind(confirmed_by)
    .execute(tx.as_mut())
    .await?;
    mark_registered(tx, w).await?;
    Ok(replaced)
}

/// The boolean payroll's roster reads follows the account: set, with its attestation, when it was not.
async fn mark_registered(tx: &mut Transaction<'_, Postgres>, w: &Writer) -> Result<(), HrError> {
    let was: Option<bool> = sqlx::query_scalar(
        "SELECT bank_account_registered FROM employee_personal_facts WHERE org_id = $1 AND employee_id = $2",
    )
    .bind(w.org)
    .bind(w.employee)
    .fetch_optional(tx.as_mut())
    .await?;
    if was == Some(true) {
        return Ok(());
    }
    crate::personal_facts::store::write_in_tx(
        tx,
        w.org,
        w.employee,
        &[("bank_account_registered", Some("true"))],
        w.actor,
    )
    .await?;
    sqlx::query(
        "INSERT INTO employee_bank_account_attestations \
           (org_id, employee_id, old_value, new_value, reason_code, attested_by) \
         VALUES ($1, $2, $3, true, $4, $5)",
    )
    .bind(w.org)
    .bind(w.employee)
    .bind(was)
    .bind(if w.source == "SELF" {
        "SELF_SERVICE"
    } else {
        "BANK_ACCOUNT_RECORDED"
    })
    .bind(w.actor)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// Tell the employee at once, on every account of theirs, that their salary account changed and who
/// changed it (HR, or the employee's own account): the notice's time is when, its link opens the
/// account page where the employee confirms, corrects or reports it. HR's writer is not told.
pub(super) async fn notify_employee(
    tx: &mut Transaction<'_, Postgres>,
    w: &Writer,
) -> Result<(), HrError> {
    let (body, skip) = if w.source == "SELF" {
        ("employee.bank_account.changed_by_self.v1", None)
    } else {
        ("employee.bank_account.changed_by_hr.v1", Some(w.actor))
    };
    sqlx::query(
        "INSERT INTO notifications (org_id, recipient_user_id, category, body, link, dedup_key) \
         SELECT $1, u.id, 'employee.bank_account', $4, \
                jsonb_build_object('type', 'screen', 'screen', 'account'), \
                'employee.bank_account:' || $2::text || ':' || to_char(now(), 'YYYYMMDDHH24MISSUS') \
           FROM users u WHERE u.org_id = $1 AND u.employee_id = $2 AND u.is_active \
            AND u.id IS DISTINCT FROM $3 \
         ON CONFLICT (org_id, recipient_user_id, dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING",
    )
    .bind(w.org)
    .bind(w.employee)
    .bind(skip)
    .bind(body)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// The account on file as this transaction locks it: who recorded it and whether it is confirmed.
pub(super) struct Current {
    pub recorded_by: Uuid,
    pub confirmed: bool,
}

/// Lock the account and check it is the one the writer saw (`expected` is its `recorded_at`, or
/// none); 409 `bank_account_changed` when it was replaced since. The person's row is taken first:
/// with no account yet there is no account row to lock, and two first entries would both pass.
pub(super) async fn expect_version(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    expected: Option<OffsetDateTime>,
) -> Result<Option<Current>, HrError> {
    sqlx::query("SELECT 1 FROM employees WHERE org_id = $1 AND id = $2 FOR NO KEY UPDATE")
        .bind(org)
        .bind(employee)
        .execute(tx.as_mut())
        .await?;
    let row: Option<(OffsetDateTime, Uuid, Option<OffsetDateTime>)> = sqlx::query_as(
        "SELECT recorded_at, recorded_by, confirmed_at FROM employee_bank_accounts \
          WHERE org_id = $1 AND employee_id = $2 FOR UPDATE",
    )
    .bind(org)
    .bind(employee)
    .fetch_optional(tx.as_mut())
    .await?;
    if row.as_ref().map(|r| r.0) != expected {
        return Err(HrError::from_kernel(
            KernelError::conflict("the salary account changed since it was read; reload it")
                .with_code("bank_account_changed"),
        ));
    }
    Ok(row.map(|(_, recorded_by, confirmed_at)| Current {
        recorded_by,
        confirmed: confirmed_at.is_some(),
    }))
}

/// The employee has an active account of their own, so confirming is theirs to do.
pub(super) async fn linked(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
) -> Result<bool, HrError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM users WHERE org_id = $1 AND employee_id = $2 AND is_active)",
    )
    .bind(org)
    .bind(employee)
    .fetch_one(tx.as_mut())
    .await?)
}
