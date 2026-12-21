// SPDX-License-Identifier: LicenseRef-Proprietary
//! The ordinary daily wage behind the severance floor and notice pay, from the contract's own
//! working day.

use console_hr_domain::contract::{ContractTerms, MonthlyStandardHours, OrdinaryDay, ordinary_day};
use console_payroll_domain::WonRatio;
use serde_json::{Value, json};

use crate::HrError;

/// The 40-hour week (8 hours a day, an 8-hour paid weekly holiday) a contract with no recorded
/// schedule is assumed to work: 2,880 × 365 / 5,040 = 208.571… monthly hours, exact. The package
/// names it as an assumption, never as the contract.
pub const STANDARD_WEEK: OrdinaryDay = OrdinaryDay {
    daily_minutes: 480,
    monthly_standard_hours: MonthlyStandardHours {
        numerator: 2880 * 365,
        denominator: 7 * 12 * 60,
    },
};

/// An ordinary daily wage and the working day it was derived from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrdinaryDailyWage {
    /// The exact daily wage. Notice pay and severance multiply this and round once.
    pub exact: WonRatio,
    /// Shown and stored for reading only, floored to the won; never multiplied.
    pub won: i64,
    /// `CONTRACT` or `STANDARD_WEEK_ASSUMED`.
    pub basis: &'static str,
    pub daily_minutes: i32,
    pub monthly_standard_hours: MonthlyStandardHours,
}

impl OrdinaryDailyWage {
    /// The record kept in the package's statutory basis: the exact hours and daily wage ratios.
    #[must_use]
    pub fn basis_json(&self) -> Value {
        json!({
            "basis": self.basis,
            "daily_minutes": self.daily_minutes,
            "monthly_standard_hours": {
                "num": self.monthly_standard_hours.numerator,
                "den": self.monthly_standard_hours.denominator,
            },
            "daily_wage": {
                "num": self.exact.num.to_string(),
                "den": self.exact.den.to_string(),
            },
        })
    }
}

/// The exact daily wage a stored package recorded, or its floored won figure for a package
/// written before the ratio was kept.
#[must_use]
pub fn recorded_daily_wage(basis: &Value, won: Option<i64>) -> Option<WonRatio> {
    let part = |key: &str| basis["daily_wage"][key].as_str()?.parse::<i128>().ok();
    match (part("num"), part("den")) {
        (Some(num), Some(den)) if den > 0 => Some(WonRatio { num, den }),
        _ => won.map(WonRatio::whole),
    }
}

/// Ordinary daily wage: the monthly ordinary wage over the contract's exact monthly standard
/// hours, times its daily hours, kept as the exact ratio
/// `monthly × daily minutes × den / (60 × num)` so nothing rounds before the payable amount.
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
    let hours = day.monthly_standard_hours;
    let exact = WonRatio {
        num: i128::from(monthly_ordinary_wage_won)
            * i128::from(day.daily_minutes)
            * i128::from(hours.denominator),
        den: 60 * i128::from(hours.numerator),
    };
    Ok(OrdinaryDailyWage {
        exact,
        won: exact
            .times_floor(1)
            .ok_or_else(|| HrError::validation("ordinary daily wage overflow"))?,
        basis,
        daily_minutes: day.daily_minutes,
        monthly_standard_hours: hours,
    })
}
