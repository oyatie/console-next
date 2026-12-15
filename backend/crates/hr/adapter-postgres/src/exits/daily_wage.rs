// SPDX-License-Identifier: LicenseRef-Proprietary
//! The ordinary daily wage behind the severance floor and notice pay, from the contract's own
//! working day.

use console_hr_domain::contract::{ContractTerms, OrdinaryDay, ordinary_day};
use serde_json::{Value, json};

use crate::HrError;

/// The 40-hour week (8 hours a day, 209 monthly standard hours) a contract with no recorded
/// schedule is assumed to work. The package names it as an assumption, never as the contract.
pub const STANDARD_WEEK: OrdinaryDay = OrdinaryDay {
    daily_minutes: 480,
    monthly_standard_hours: 209,
};

/// An ordinary daily wage and the working day it was derived from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrdinaryDailyWage {
    pub won: i64,
    /// `CONTRACT` or `STANDARD_WEEK_ASSUMED`.
    pub basis: &'static str,
    pub daily_minutes: i32,
    pub monthly_standard_hours: i64,
}

impl OrdinaryDailyWage {
    /// The record kept in the package's statutory basis.
    #[must_use]
    pub fn basis_json(&self) -> Value {
        json!({
            "basis": self.basis,
            "daily_minutes": self.daily_minutes,
            "monthly_standard_hours": self.monthly_standard_hours,
        })
    }
}

/// Ordinary daily wage: the ordinary hourly wage (monthly ordinary wage ÷ the contract's monthly
/// standard hours) times the contract's daily hours, multiplied before dividing in i128 and floored
/// to the won. Flooring the hourly wage first understated a 209-hour month by up to 7 won a day.
/// A contract that records no schedule is taken to work the standard week, and the result says so.
/// # Errors
/// Refuses a partly recorded or unusable contract schedule, and an overflowing result.
pub fn ordinary_daily_wage(
    monthly_ordinary_wage_won: i64,
    terms: Option<&ContractTerms>,
) -> Result<OrdinaryDailyWage, HrError> {
    let recorded = terms
        .map(ordinary_day)
        .transpose()
        .map_err(HrError::from_kernel)?
        .flatten();
    let (basis, day) = match recorded {
        Some(day) => ("CONTRACT", day),
        None => ("STANDARD_WEEK_ASSUMED", STANDARD_WEEK),
    };
    let won = i128::from(monthly_ordinary_wage_won) * i128::from(day.daily_minutes)
        / (60 * i128::from(day.monthly_standard_hours));
    Ok(OrdinaryDailyWage {
        won: i64::try_from(won).map_err(|_| HrError::validation("ordinary daily wage overflow"))?,
        basis,
        daily_minutes: day.daily_minutes,
        monthly_standard_hours: day.monthly_standard_hours,
    })
}
