//! Corrections of the employment-profile fields (phone, employment type, pay
//! and its unit, probation end date, and the contract end date an import
//! records). The columns and their console_rt UPDATE
//! grant come from the EMP-MODEL migration; `employee_employment_profiles` is
//! not a canonical object table, so the HR adapter writes it directly.

use http::StatusCode;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::refusal;
use crate::HrError;
use crate::digest::sha256_hex;

pub(crate) const PROFILE_FIELDS: [&str; 6] = [
    "phone",
    "employment_type",
    "base_pay",
    "pay_unit",
    "probation_end_date",
    "contract_end_date",
];

/// Current profile values, `None` when the employee has no profile row (an
/// imported record).
pub(crate) struct ProfileValues {
    /// `None`: not recorded (an imported profile, MR-7).
    pub phone_e164: Option<String>,
    pub employment_type: Option<String>,
    pub base_pay: Option<String>,
    pub pay_unit: Option<String>,
    pub probation_end_date: Option<String>,
    pub probation_confirmed: bool,
    pub contract_end_date: Option<String>,
}

pub(crate) fn profile_from_row(
    row: &sqlx::postgres::PgRow,
) -> Result<Option<ProfileValues>, HrError> {
    let has_profile: bool = row.try_get("has_profile")?;
    if !has_profile {
        return Ok(None);
    }
    Ok(Some(ProfileValues {
        phone_e164: row.try_get("phone_e164")?,
        employment_type: row.try_get("employment_type")?,
        base_pay: row.try_get("base_pay")?,
        pay_unit: row.try_get("pay_unit")?,
        probation_end_date: row.try_get("probation_end_date")?,
        probation_confirmed: row.try_get("probation_confirmed")?,
        contract_end_date: row.try_get("contract_end_date")?,
    }))
}

impl ProfileValues {
    pub(crate) fn get(&self, field: &str) -> Option<&str> {
        match field {
            "phone" => self.phone_e164.as_deref(),
            "employment_type" => self.employment_type.as_deref(),
            "base_pay" => self.base_pay.as_deref(),
            "pay_unit" => self.pay_unit.as_deref(),
            "probation_end_date" => self.probation_end_date.as_deref(),
            "contract_end_date" => self.contract_end_date.as_deref(),
            _ => None,
        }
    }
}

/// Writes the corrected profile values. `value_of` is `None` for a field not
/// in the correction and `Some(None)` for one cleared (the probation end date, and what
/// the rollback of an import takes back). base_pay also fills base_pay_won once a pay unit is (or becomes)
/// recorded (the E5 pair). With no profile, a phone alone is kept on the
/// person (as self-service keeps it), and the first employment type creates the
/// profile; any other field needs the profile.
pub(crate) async fn update_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    (org, actor, employee_id): (Uuid, Uuid, Uuid),
    has_profile: bool,
    value_of: impl Fn(&str) -> Option<Option<String>>,
) -> Result<(), HrError> {
    let phone_only = PROFILE_FIELDS
        .iter()
        .all(|field| *field == "phone" || value_of(field).is_none());
    if let (false, true, Some(phone)) = (has_profile, phone_only, value_of("phone")) {
        sqlx::query(
            "SELECT console_revise_person_facts($1, COALESCE(console_employee_person($1, $2), \
             console_bind_employee_person($1, $2, $4)), jsonb_build_object('phone', $3::text), $4)",
        )
        .bind(org)
        .bind(employee_id)
        .bind(phone)
        .bind(actor)
        .execute(tx.as_mut())
        .await?;
        return Ok(());
    }
    if let (false, Some(Some(kind))) = (has_profile, value_of("employment_type")) {
        first_in_tx(tx, (org, actor, employee_id), &kind).await?;
    } else if !has_profile {
        return Err(refusal(
            StatusCode::CONFLICT,
            "employee_profile_missing",
            "this employee has no employment profile to correct",
        ));
    }
    let set = |name: &str| value_of(name).flatten();
    let given: Vec<&str> = (PROFILE_FIELDS.into_iter())
        .filter(|field| value_of(field).is_some())
        .collect();
    sqlx::query(
        "UPDATE employee_employment_profiles SET \
         phone_e164 = CASE WHEN 'phone' = ANY($7) THEN $3 ELSE phone_e164 END, \
         employment_type = CASE WHEN 'employment_type' = ANY($7) THEN $4 ELSE employment_type END, \
         base_pay = COALESCE($5::numeric, base_pay), \
         pay_unit = COALESCE($6, pay_unit), \
         base_pay_won = CASE WHEN COALESCE($6, pay_unit) IS NULL THEN base_pay_won \
                             ELSE COALESCE($5::bigint, base_pay_won) END, \
         probation_end_date = CASE WHEN 'probation_end_date' = ANY($7) THEN $8::date \
                                   ELSE probation_end_date END, \
         contract_end_date = CASE WHEN 'contract_end_date' = ANY($7) THEN $9::date \
                                  ELSE contract_end_date END \
         WHERE org_id = $1 AND employee_id = $2",
    )
    .bind(org)
    .bind(employee_id)
    .bind(set("phone"))
    .bind(set("employment_type"))
    .bind(set("base_pay"))
    .bind(set("pay_unit"))
    .bind(&given)
    .bind(set("probation_end_date"))
    .bind(set("contract_end_date"))
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// An imported person's first employment type is their profile, as a roster
/// import that names it makes one. The key is the person: a second writer
/// waiting on the locked record finds the profile and corrects it.
async fn first_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    (org, actor, employee_id): (Uuid, Uuid, Uuid),
    kind: &str,
) -> Result<(), HrError> {
    let key = format!("first-employment-type:{employee_id}");
    sqlx::query(
        "INSERT INTO employee_employment_profiles \
           (employee_id, org_id, employment_type, idempotency_key, request_hash, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(employee_id)
    .bind(org)
    .bind(kind)
    .bind(&key)
    .bind(sha256_hex(key.as_bytes()))
    .bind(actor)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
