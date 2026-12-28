// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{RecordContractRequest, Stored, load_stored};
use crate::HrError;
use crate::pay_right::{guard_pay_change, may_read_pay, pay_closed};
use console_hr_application::contract::ContractRowsPort;
use console_hr_domain::contract::{
    ContractRow, ContractTerms, MonthlyStandardHours, handed_on, in_force, monthly_standard_hours,
    ordinary_day, pay_undetermined, validate_terms, validate_unpaid_terms,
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
        load_rows(tx, org, employee).await
    }
}

pub(crate) async fn load_rows(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    employee_id: Uuid,
) -> Result<Vec<ContractRow>, HrError> {
    Ok(load_stored(tx, org_id, employee_id)
        .await?
        .into_iter()
        .map(|s| s.row)
        .collect())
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

/// The recorded pay a request leaves alone: that of the corrected row, of the contract that runs up to the
/// new one for the same hours, or of the profile while there is no contract. A labour contract without a
/// wage has none, and the profile of somebody rehired may still name the pay of the time before.
async fn kept_pay(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    terms: &ContractTerms,
    supersedes: Option<Uuid>,
    rows: &[ContractRow],
) -> Result<Option<(i64, PayUnit)>, HrError> {
    let kept = match supersedes {
        Some(target) => rows.iter().find(|row| row.id == target),
        None => handed_on(rows, terms),
    };
    if let Some(row) = kept.filter(|row| !pay_undetermined(&row.terms)) {
        return Ok(Some((row.terms.wage_won, row.terms.pay_unit)));
    }
    if !rows.is_empty() {
        return Ok(None);
    }
    let profile: Option<(Option<i64>, Option<String>)> = sqlx::query_as(
        "SELECT p.base_pay_won, p.pay_unit FROM employee_employment_profiles p \
         WHERE p.org_id = $1 AND p.employee_id = $2 \
           AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events l \
                            WHERE l.org_id = p.org_id AND l.employee_id = p.employee_id \
                              AND l.event_type = 'REHIRE' AND l.state = 'APPLIED')",
    )
    .bind(org)
    .bind(employee)
    .fetch_optional(tx.as_mut())
    .await?;
    match profile {
        Some((Some(won), Some(unit))) => Ok(Some((won, PayUnit::parse(&unit)?))),
        _ => Ok(None),
    }
}

/// The terms a record or correction request states, validated at the boundary. A pay it states is refused
/// before anything stored under its Idempotency-Key is looked at, so no answer says whether a guess is
/// right. A pay it leaves out stays as recorded; where none carries over and the caller may not set one,
/// the contract is recorded without a wage.
pub(super) async fn terms_of(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
    command_id: Uuid,
    request: &RecordContractRequest,
    all: &[Stored],
) -> Result<ContractTerms, HrError> {
    let rows: Vec<ContractRow> = all.iter().map(|stored| stored.row.clone()).collect();
    let mut terms = ContractTerms {
        kind: request.kind,
        start_date: parse_yyyy_mm_dd(&request.start_date)?,
        end_date: request
            .end_date
            .as_deref()
            .map(parse_yyyy_mm_dd)
            .transpose()?,
        wage_won: 0,
        pay_unit: rows
            .first()
            .map_or(PayUnit::Monthly, |row| row.terms.pay_unit),
        weekly_minutes: request.weekly_minutes,
        daily_minutes: request.daily_minutes,
        scheduled_days_per_week: request.scheduled_days_per_week,
        weekly_paid_minutes: request.weekly_paid_minutes,
        terms_effective_from: None,
    };
    let org = *principal.org_id.as_uuid();
    let kept = kept_pay(tx, org, employee, &terms, request.supersedes_id, &rows).await?;
    match (request.wage_won, request.pay_unit) {
        (Some(won), Some(unit)) => {
            // Whoever may see the recorded pay may repeat it.
            if kept != Some((won, unit)) || !may_read_pay(tx, principal, employee).await? {
                guard_pay_change(tx, principal, employee).await?;
            }
            (terms.wage_won, terms.pay_unit) = (won, unit);
            validate_terms(&terms)?;
        }
        (None, None) => {
            let replayed = all.iter().find(|stored| stored.command_id == command_id);
            let kept = replayed.map_or(kept, |stored| {
                Some((stored.row.terms.wage_won, stored.row.terms.pay_unit))
            });
            if let Some(pay) = kept {
                (terms.wage_won, terms.pay_unit) = pay;
            } else if pay_closed(tx, principal, &[employee]).await?.is_empty() {
                return Err(HrError::validation(
                    "wage_won and pay_unit are required: no pay is recorded to keep",
                ));
            }
            validate_unpaid_terms(&terms)?;
        }
        _ => {
            return Err(HrError::validation(
                "wage_won and pay_unit are stated together",
            ));
        }
    }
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
