// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{RecordContractRequest, Stored};
use crate::HrError;
use crate::pay_right::guard_pay_change;
use console_hr_application::contract::ContractRowsPort;
use console_hr_domain::contract::{
    ContractRow, ContractTerms, MonthlyStandardHours, in_force, monthly_standard_hours,
    ordinary_day, validate_terms,
};
use console_hr_domain::profile::enums::PayUnit;
use console_hr_domain::text::parse_yyyy_mm_dd;
use console_platform_authz::Principal;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

pub struct ContractRows;

impl ContractRowsPort<Transaction<'_, Postgres>> for ContractRows {
    type Error = HrError;
    async fn load_rows(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        org: Uuid,
        employee: Uuid,
    ) -> Result<Vec<ContractRow>, HrError> {
        super::load_rows(tx, org, employee).await
    }
}

/// Appends one validated row in the caller's transaction; the registration
/// (EMP-CREATE) records the first contract through it.
pub(crate) async fn insert_row(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_id: Uuid,
    employee_id: Uuid,
    command_id: Uuid,
    terms: &ContractTerms,
    supersedes_id: Option<Uuid>,
    actor: Uuid,
) -> Result<Uuid, HrError> {
    Ok(sqlx::query_scalar(
        "INSERT INTO employee_contracts (org_id, employee_id, command_id, kind, start_date, \
         end_date, wage_won, pay_unit, weekly_minutes, supersedes_id, created_by, \
         daily_minutes, scheduled_days_per_week, weekly_paid_minutes, terms_effective_from) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) RETURNING id",
    )
    .bind(org_id)
    .bind(employee_id)
    .bind(command_id)
    .bind(terms.kind.as_str())
    .bind(terms.start_date)
    .bind(terms.end_date)
    .bind(terms.wage_won)
    .bind(terms.pay_unit.as_str())
    .bind(terms.weekly_minutes)
    .bind(supersedes_id)
    .bind(actor)
    .bind(terms.daily_minutes)
    .bind(terms.scheduled_days_per_week)
    .bind(terms.weekly_paid_minutes)
    .bind(terms.terms_effective_from)
    .fetch_one(tx.as_mut())
    .await?)
}

/// The pay a request states, or the recorded one it leaves alone: that of the corrected row, of the
/// contract running before the new one, or of the profile while there is no contract. An earlier
/// contract than any recorded takes none of them, so a pay is never carried back unseen.
pub(super) async fn pay_of(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
    command_id: Uuid,
    request: &RecordContractRequest,
    all: &[Stored],
) -> Result<(i64, PayUnit), HrError> {
    match (request.wage_won, request.pay_unit) {
        (Some(won), Some(unit)) => {
            // A replay repeats what its sender typed; the caller compares it with the stored row.
            if !all.iter().any(|stored| stored.command_id == command_id) {
                guard_pay_change(tx, principal, employee).await?;
            }
            return Ok((won, unit));
        }
        (None, None) => {}
        _ => {
            return Err(HrError::validation(
                "wage_won and pay_unit are stated together",
            ));
        }
    }
    let start = parse_yyyy_mm_dd(&request.start_date)?;
    let kept = match request.supersedes_id {
        Some(target) => all.iter().find(|stored| stored.row.id == target),
        None => all
            .iter()
            .filter(|stored| {
                stored.row.terms.start_date <= start
                    && !(all.iter()).any(|later| later.row.supersedes_id == Some(stored.row.id))
            })
            .max_by_key(|stored| stored.row.terms.start_date),
    };
    if let Some(stored) = kept {
        return Ok((stored.row.terms.wage_won, stored.row.terms.pay_unit));
    }
    if all.is_empty() {
        let profile: Option<(Option<i64>, Option<String>)> = sqlx::query_as(
            "SELECT base_pay_won, pay_unit FROM employee_employment_profiles \
             WHERE org_id = $1 AND employee_id = $2",
        )
        .bind(principal.org_id.as_uuid())
        .bind(employee)
        .fetch_optional(tx.as_mut())
        .await?;
        if let Some((Some(won), Some(unit))) = profile {
            return Ok((won, PayUnit::parse(&unit)?));
        }
    }
    guard_pay_change(tx, principal, employee).await?;
    Err(HrError::validation(
        "wage_won and pay_unit are required: no pay is recorded to keep",
    ))
}

/// The terms a record or correction request states, validated at the boundary.
pub(super) fn terms_of(
    request: &RecordContractRequest,
    (wage_won, pay_unit): (i64, PayUnit),
) -> Result<ContractTerms, HrError> {
    let terms = ContractTerms {
        kind: request.kind,
        start_date: parse_yyyy_mm_dd(&request.start_date)?,
        end_date: request
            .end_date
            .as_deref()
            .map(parse_yyyy_mm_dd)
            .transpose()?,
        wage_won,
        pay_unit,
        weekly_minutes: request.weekly_minutes,
        daily_minutes: request.daily_minutes,
        scheduled_days_per_week: request.scheduled_days_per_week,
        weekly_paid_minutes: request.weekly_paid_minutes,
        terms_effective_from: None,
    };
    validate_terms(&terms)?;
    Ok(terms)
}

/// The exact monthly standard hours the contract in force on `day` derives from its recorded working
/// day: unrounded, since a minimum-wage check must not divide by hours rounded in the employer's favour.
/// `None` when it records none, and when its history does not name one contract on that day or records
/// the day only in part: the caller then keeps its own figure.
/// # Errors
/// Only a failed read.
pub async fn contract_standard_hours_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    day: Date,
) -> Result<Option<MonthlyStandardHours>, HrError> {
    let rows = super::load_rows(tx, org, employee).await?;
    let Some(row) = in_force(&rows, day) else {
        return Ok(None);
    };
    // The same validity as the settlement's working day: a whole schedule of at least an hour a month.
    Ok(match ordinary_day(&row.terms) {
        Ok(Some(_)) => monthly_standard_hours(&row.terms),
        _ => None,
    })
}
