// SPDX-License-Identifier: LicenseRef-Proprietary
//! The employment profile an applied run creates or completes.

use serde_json::Value;
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::digest::sha256_hex;

/// A new person's profile when their row says something it holds, else their mobile phone alone;
/// `true` when a profile was created now.
pub(super) async fn first(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    who: (Uuid, Uuid, Uuid),
    (phone, person): (Option<&str>, &Value),
    key: &str,
) -> Result<bool, HrError> {
    let kind = person["employment_type"].as_str();
    let dated = person["contract_end_date"].is_string() || person["probation_end_date"].is_string();
    if kind.is_some() || dated {
        return create(tx, who, kind, (phone, person), key).await;
    }
    if let Some(phone) = phone {
        phone_fact(tx, who, phone).await?;
    }
    Ok(false)
}

/// The profile from the employment type (none while it is unknown, as registering a
/// person without one leaves it), the file's mobile phone (W12; pay unknown) and its
/// contract end date and probation end date (r3:hire-16); `true` when it was created now.
pub(super) async fn create(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, actor, employee): (Uuid, Uuid, Uuid),
    kind: Option<&str>,
    (phone, person): (Option<&str>, &Value),
    key: &str,
) -> Result<bool, HrError> {
    let done = sqlx::query(
        "INSERT INTO employee_employment_profiles \
           (employee_id, org_id, employment_type, idempotency_key, request_hash, created_by, \
            phone_e164, contract_end_date, probation_end_date) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8::DATE, $9::DATE) \
         ON CONFLICT (employee_id) DO NOTHING",
    )
    .bind(employee)
    .bind(org)
    .bind(kind)
    .bind(key)
    .bind(sha256_hex(key.as_bytes()))
    .bind(actor)
    .bind(phone)
    .bind(person["contract_end_date"].as_str())
    .bind(person["probation_end_date"].as_str())
    .execute(tx.as_mut())
    .await?;
    Ok(done.rows_affected() == 1)
}

/// The employment type of a profile that has none; `false` when one was recorded since the plan.
pub(super) async fn fill_type(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, _, employee): (Uuid, Uuid, Uuid),
    kind: &str,
) -> Result<bool, HrError> {
    let done = sqlx::query(
        "UPDATE employee_employment_profiles SET employment_type = $3 \
         WHERE org_id = $1 AND employee_id = $2 AND employment_type IS NULL",
    )
    .bind(org)
    .bind(employee)
    .bind(kind)
    .execute(tx.as_mut())
    .await?;
    Ok(done.rows_affected() == 1)
}

/// A new person's mobile phone when nothing else needs a profile: kept as
/// their phone fact, which needs none (as self-service keeps it). A rollback
/// voids the person, and the void clears the fact with the rest of their history.
async fn phone_fact(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, actor, employee): (Uuid, Uuid, Uuid),
    phone: &str,
) -> Result<(), HrError> {
    sqlx::query(
        "SELECT console_revise_person_facts($1, console_employee_person($1, $2), \
         jsonb_build_object('phone', $3::text), $4)",
    )
    .bind(org)
    .bind(employee)
    .bind(phone)
    .bind(actor)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
