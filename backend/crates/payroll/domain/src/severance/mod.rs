// SPDX-License-Identifier: LicenseRef-Proprietary
use time::Date;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeverancePayInput {
    /// Start of the unpaid severance accrual period.
    pub hire_date: Date,
    /// Continuous service start used for statutory eligibility.
    pub service_start_date: Date,
    pub exit_date: Date,
    pub average_wage_period_start: Date,
    pub average_wage_period_end: Date,
    pub average_wage_calendar_days: i64,
    pub average_wage_total_won: i64,
    /// 1-day ordinary wage in won.
    ///
    /// MANDATORY (not `Option`) by design: Labor Standards Act Enforcement Decree
    /// Article 2(2) requires
    /// severance to use the HIGHER of the average wage and the ordinary wage, so
    /// every caller must supply this. A plain field makes omission a *compile*
    /// error rather than a silent average-wage-only fall back — which is exactly
    /// the under-calculation bug that hurts the absence→exit population whose
    /// depressed 3-month window yields an artificially low average wage. The
    /// caller derives this daily figure from the monthly ordinary wage and the
    /// contract's exact monthly standard hours, and passes it unrounded.
    /// A payable draft rejects a non-positive value in `build_severance_pay_draft`.
    pub ordinary_daily_wage: WonRatio,
}

/// An exact won amount `num / den`, carried unrounded until the payable amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WonRatio {
    pub num: i128,
    pub den: i128,
}

impl WonRatio {
    #[must_use]
    pub fn whole(won: i64) -> Self {
        Self {
            num: i128::from(won),
            den: 1,
        }
    }

    /// `self × factor`, floored to the whole won: for figures shown for reading only.
    /// `None` on a non-positive denominator or overflow.
    #[must_use]
    pub fn times_floor(self, factor: i128) -> Option<i64> {
        if self.den <= 0 {
            return None;
        }
        i64::try_from(self.num.checked_mul(factor)?.div_euclid(self.den)).ok()
    }

    /// `self × factor`, rounded up to the whole won: the single rounding of an earning
    /// worked out from a ratio (severance, notice pay), so a statutory entitlement is never
    /// below its exact value. No statute sets a unit for these; the cost is under one won.
    /// `None` on a non-positive denominator or overflow.
    #[must_use]
    pub fn times_ceil(self, factor: i128) -> Option<i64> {
        if self.den <= 0 {
            return None;
        }
        let product = self.num.checked_mul(factor)?;
        let floor = product.div_euclid(self.den);
        let up = i128::from(product.rem_euclid(self.den) != 0);
        i64::try_from(floor.checked_add(up)?).ok()
    }
}
