// SPDX-License-Identifier: LicenseRef-Proprietary
//! The employment profile of a rehired person's new period.

use console_hr_domain::text::parse_yyyy_mm_dd;
use console_platform_authz::Principal;
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::directory::create_rehire_input::RehireEmployeeRequest;
use crate::directory::normalize::normalize_phone_e164;
use crate::pay_right::{pay_closed, pay_right_required};

/// Writes the profile of the new period: the employment type and contract
/// window replace the last period's, probation restarts empty. A profile without
/// an employment type is still to be completed, so phone and pay are asked for
/// as they are without one. A pay that is recorded and not this account's to change is neither asked for
/// nor taken: it stays.
pub(super) async fn write(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    principal: &Principal,
    employee_id: Uuid,
    request: &RehireEmployeeRequest,
    has_typed_profile: bool,
    hash: &str,
) -> Result<(), HrError> {
    let (org, actor) = (*principal.org_id.as_uuid(), *principal.user_id.as_uuid());
    let contract_start = request
        .contract_end_date
        .as_ref()
        .map(|_| request.hire_date.as_str());
    if has_typed_profile {
        sqlx::query(
            "UPDATE employee_employment_profiles SET employment_type = $3, \
                    contract_start_date = $4::DATE, contract_end_date = $5::DATE, \
                    probation_end_date = NULL, probation_confirmed_at = NULL, \
                    probation_confirmed_by = NULL \
             WHERE org_id = $1 AND employee_id = $2",
        )
        .bind(org)
        .bind(employee_id)
        .bind(&request.employment_type)
        .bind(contract_start)
        .bind(request.contract_end_date.as_deref())
        .execute(tx.as_mut())
        .await?;
        return Ok(());
    }
    let phone = request
        .phone
        .clone()
        .ok_or_else(|| {
            HrError::validation("phone is required when the former employee has no employment type")
        })
        .and_then(normalize_phone_e164)?;
    let recorded = !pay_closed(tx, principal, &[employee_id]).await?.is_empty();
    if recorded && (request.base_pay_won.is_some() || request.pay_unit.is_some()) {
        return Err(pay_right_required());
    }
    let won = request.base_pay_won;
    if won.is_none() && !recorded {
        return Err(HrError::validation(
            "base_pay_won is required when the former employee has no employment type",
        ));
    }
    let contracts = crate::contract::load_rows(tx, org, employee_id).await?;
    let hired = parse_yyyy_mm_dd(&request.hire_date)?;
    let pay_unit = request.pay_unit.as_deref().or_else(|| {
        won.and(console_hr_domain::contract::in_force(&contracts, hired))
            .map(|contract| contract.terms.pay_unit.as_str())
    });
    if won.is_some_and(|won| won < 0) {
        return Err(HrError::validation("base_pay_won must not be negative"));
    }
    // Released clients can omit the unit; preserve the legacy amount without inventing a typed wage.
    sqlx::query(
        "INSERT INTO employee_employment_profiles (employee_id, org_id, employment_type, \
             phone_e164, base_pay, base_pay_won, idempotency_key, request_hash, created_by, \
             contract_start_date, contract_end_date, pay_unit) \
         VALUES ($1, $2, $3, $4, $5::numeric, CASE WHEN $11::text IS NULL THEN NULL ELSE $5 END, \
                 $6, $7, $8, $9::DATE, $10::DATE, $11) \
         ON CONFLICT (employee_id) DO UPDATE SET employment_type = EXCLUDED.employment_type, \
             phone_e164 = EXCLUDED.phone_e164, \
             base_pay = COALESCE(EXCLUDED.base_pay, employee_employment_profiles.base_pay), \
             base_pay_won = CASE WHEN EXCLUDED.base_pay IS NULL \
                 THEN employee_employment_profiles.base_pay_won ELSE EXCLUDED.base_pay_won END, \
             pay_unit = CASE WHEN EXCLUDED.base_pay IS NULL \
                 THEN employee_employment_profiles.pay_unit ELSE EXCLUDED.pay_unit END, \
             contract_start_date = EXCLUDED.contract_start_date, \
             contract_end_date = EXCLUDED.contract_end_date, probation_end_date = NULL, \
             probation_confirmed_at = NULL, probation_confirmed_by = NULL",
    )
    .bind(employee_id)
    .bind(org)
    .bind(&request.employment_type)
    .bind(phone)
    .bind(won)
    .bind(&request.idempotency_key)
    .bind(hash)
    .bind(actor)
    .bind(contract_start)
    .bind(request.contract_end_date.as_deref())
    .bind(pay_unit)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
