// SPDX-License-Identifier: LicenseRef-Proprietary
use super::RecordContractRequest;
use crate::HrError;
use console_hr_application::contract::ContractRowsPort;
use console_hr_domain::contract::{
    ContractRow, ContractTerms, MonthlyStandardHours, in_force, monthly_standard_hours,
    ordinary_day, validate_terms,
};
use console_hr_domain::text::parse_yyyy_mm_dd;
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

/// The terms a record or correction request states, validated at the boundary.
pub(super) fn terms_of(request: &RecordContractRequest) -> Result<ContractTerms, HrError> {
    let terms = ContractTerms {
        kind: request.kind,
        start_date: parse_yyyy_mm_dd(&request.start_date)?,
        end_date: request
            .end_date
            .as_deref()
            .map(parse_yyyy_mm_dd)
            .transpose()?,
        wage_won: request.wage_won,
        pay_unit: request.pay_unit,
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
