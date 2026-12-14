// SPDX-License-Identifier: LicenseRef-Proprietary
//! The monthly standard hours the minimum-wage check divides the wage by: the employment contract's
//! recorded working day wins over the contract wage's stored hours; without one, the stored hours stand.
use super::{Date, RestError, Uuid};
use console_hr_adapter_postgres::contract::contract_standard_hours_in_tx;
use sqlx::{Postgres, Transaction};

/// The hours the contract in force on `day` derives from its working day, if it records one.
pub(super) async fn contract_hours_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    day: Date,
) -> Result<Option<i32>, RestError> {
    let hours = contract_standard_hours_in_tx(tx, org, employee, day)
        .await
        .map_err(|error| RestError::new(error.status, error.code, error.message))?;
    Ok(hours.and_then(|hours| i32::try_from(hours).ok()))
}

/// The hours used and their source, as the draft names it.
pub(super) fn standard_hours(stored: i32, contract: Option<i32>) -> (i32, &'static str) {
    contract.map_or((stored, "CONTRACT_WAGE"), |hours| {
        (hours, "CONTRACT_WORKING_DAY")
    })
}
