// SPDX-License-Identifier: LicenseRef-Proprietary

use console_kernel_core::{EffectivePeriod, KernelError};
use time::Date;
use time::macros::date;

use crate::{Instrument, statutory_instruments_retrieved_on};

/// Monthly prescribed working hours as an exact ratio. A contract's working day makes a fraction,
/// (weekly + paid weekly minutes) × 365 / 5040; a figure a person entered is whole (n / 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StandardHours {
    pub numerator: i64,
    pub denominator: i64,
}

impl StandardHours {
    /// The figure shown: whole hours, rounded half up (173.8 is 174). Never the divisor of a floor.
    #[must_use]
    pub fn whole(self) -> Option<i32> {
        let (numerator, denominator) = (i128::from(self.numerator), i128::from(self.denominator));
        i32::try_from((numerator + denominator / 2).checked_div(denominator)?).ok()
    }
}

impl From<i32> for StandardHours {
    fn from(hours: i32) -> Self {
        Self {
            numerator: hours.into(),
            denominator: 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinimumWageCheck {
    pub hourly_floor_won: i64,
    pub monthly_209h_floor_won: i64,
    /// The hours as shown: whole, rounded half up.
    pub monthly_standard_hours: Option<i32>,
    /// Monthly remuneration ÷ the exact monthly prescribed working hours, floored. `None`
    /// without the hours.
    pub effective_hourly_won: Option<i64>,
    /// `None` means "not comparable", which is not a pass.
    pub passes: Option<bool>,
    pub instrument: Instrument,
}

/// Minimum Wage Act Article 10 — the comparator `minimum_wage_on` never had. Wages for a
/// period are judged by the floor in force when the period ends, whenever they are paid.
/// # Errors
/// No rate covers `period_end`.
pub fn check_minimum_wage(
    monthly_remuneration_won: i64,
    monthly_standard_hours: Option<StandardHours>,
    period_end: Date,
) -> Result<MinimumWageCheck, KernelError> {
    let rate = minimum_wage_on(period_end)?;
    let hours = monthly_standard_hours.filter(|hours| hours.numerator > 0 && hours.denominator > 0);
    // A floor divides by the exact hours: rounding them down would pass a wage under it.
    let effective_hourly_won = hours.and_then(|hours| {
        let won = i128::from(monthly_remuneration_won) * i128::from(hours.denominator);
        i64::try_from(won / i128::from(hours.numerator)).ok()
    });
    Ok(MinimumWageCheck {
        hourly_floor_won: rate.hourly_won,
        monthly_209h_floor_won: rate.monthly_209h_won,
        monthly_standard_hours: hours.and_then(StandardHours::whole),
        effective_hourly_won,
        passes: effective_hourly_won.map(|hourly| hourly >= rate.hourly_won),
        instrument: rate.instrument,
    })
}

impl MinimumWageCheck {
    #[must_use]
    pub fn blocker_code(&self) -> Option<&'static str> {
        match self.passes {
            Some(false) => Some("MINIMUM_WAGE_BELOW_FLOOR"),
            None => Some("MINIMUM_WAGE_NOT_COMPARABLE"),
            Some(true) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MinimumWageRate {
    pub period: EffectivePeriod,
    pub hourly_won: i64,
    /// 10,320 × 8. OURS, not the Minister's — the public notice carries no
    /// daily figure.
    pub daily_8h_won: i64,
    pub monthly_209h_won: i64,
    pub instrument: Instrument,
}

#[must_use]
pub fn minimum_wage_rates() -> Vec<MinimumWageRate> {
    vec![
        MinimumWageRate {
            period: EffectivePeriod::new(date!(2026 - 01 - 01), Some(date!(2027 - 01 - 01))),
            hourly_won: 10_320,
            daily_8h_won: 82_560,
            monthly_209h_won: 2_156_880,
            instrument: Instrument {
                name_ko: "2026년 적용 최저임금 고시",
                article_ko: "1. 모든 산업 시간급 10,320원 · 월환산액 2,156,880원(209시간) · 2. 사업의 종류별 구분 없이 모든 사업장에 동일하게 적용 · 3. 적용기간 2026.1.1.~2026.12.31.",
                promulgation_ko: "고용노동부고시 제2025-47호 (발령 2025. 8. 5.)",
                enforced_on: date!(2026 - 01 - 01),
                url: "https://www.law.go.kr/행정규칙/2026년 적용 최저임금 고시",
                retrieved_on: statutory_instruments_retrieved_on(),
            },
        },
        MinimumWageRate {
            period: EffectivePeriod::new(date!(2027 - 01 - 01), Some(date!(2028 - 01 - 01))),
            hourly_won: 10_700,
            daily_8h_won: 85_600,
            monthly_209h_won: 2_236_300,
            instrument: Instrument {
                name_ko: "2027년 적용 최저임금 고시",
                article_ko: "1. 모든 산업 시간급 10,700원 · 월환산액 2,236,300원(209시간) · 2. 사업의 종류별 구분 없이 모든 사업장에 동일하게 적용, 도급제 근로자에 대해 별도 적용하지 않음 · 3. 적용기간 2027.1.1.~2027.12.31.",
                promulgation_ko: "고용노동부고시 제2026-60호 (발령 2026. 8. 5.)",
                enforced_on: date!(2027 - 01 - 01),
                url: "https://www.law.go.kr/LSW/admRulInfoR.do?admRulSeq=2100000283564",
                // Read directly from law.go.kr admRulSeq=2100000283564 (issued
                // 2026-08-05, effective 2027-01-01, flSeq=167847381) on
                // 2026-10-20 UTC.
                retrieved_on: date!(2026 - 10 - 20),
            },
        },
    ]
}

pub fn minimum_wage_on(day: Date) -> Result<MinimumWageRate, KernelError> {
    minimum_wage_rates()
        .into_iter()
        .find(|rate| rate.period.contains(day))
        .ok_or_else(|| KernelError::validation(format!("missing minimum wage for {day}")))
}
