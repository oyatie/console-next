// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::{
    ContributionCode, EffectivePeriod, Instrument, MonthlyBaseLimit, MonthlyPremiumClamp,
    StatutoryRate, contribution_rate_on, national_pension_base_limits,
    statutory_component::statutory_component, statutory_instruments_retrieved_on,
};
use console_kernel_core::KernelError;
use time::{Date, macros::date};

#[must_use]
pub fn health_premium_bands() -> Vec<(EffectivePeriod, MonthlyPremiumClamp)> {
    let band_2026 = (
        EffectivePeriod::new(date!(2026 - 01 - 01), Some(date!(2027 - 01 - 01))),
        MonthlyPremiumClamp {
            floor_won: 20_160,
            cap_won: 9_183_480,
            instrument: Instrument {
                name_ko: "월별 건강보험료액의 상한과 하한에 관한 고시",
                article_ko: "직장가입자의 보수월액보험료 — 상한 9,183,480원 / 하한 20,160원",
                promulgation_ko: "보건복지부고시 제2025-222호 (발령 2025. 12. 24.)",
                enforced_on: date!(2026 - 01 - 01),
                url: "https://www.law.go.kr/LSW/admRulInfoR.do?admRulSeq=2100000270472",
                retrieved_on: statutory_instruments_retrieved_on(),
            },
            provisional: false,
        },
    );
    // No 2027 notice has been issued, so the 2026 bounds carry forward provisionally.
    let band_2027 = (
        EffectivePeriod::new(date!(2027 - 01 - 01), Some(date!(2028 - 01 - 01))),
        MonthlyPremiumClamp {
            instrument: Instrument {
                retrieved_on: date!(2026 - 12 - 11),
                ..band_2026.1.instrument
            },
            provisional: true,
            ..band_2026.1
        },
    );
    vec![band_2026, band_2027]
}

pub fn health_premium_band_on(day: Date) -> Result<MonthlyPremiumClamp, KernelError> {
    health_premium_bands()
        .into_iter()
        .find(|(period, _)| period.contains(day))
        .map(|(_, band)| band)
        .ok_or_else(|| KernelError::validation(format!("HEALTH_PREMIUM_BAND_MISSING: {day}")))
}

pub fn national_pension_limit_on(day: Date) -> Result<MonthlyBaseLimit, KernelError> {
    national_pension_base_limits()
        .into_iter()
        .find(|limit| limit.period.contains(day))
        .ok_or_else(|| KernelError::validation(format!("missing pension base limit for {day}")))
}

/// Standard monthly income from the declared monthly income — National Pension
/// Act Enforcement Decree Article 5.
///
/// Read in force on 2026-08-01 from **`target=eflaw`** — (statute ID 002833,
/// MST 272577, efYd 2026-01-01), Presidential Decree No. 35602. The pinned
/// `efYd` is the anchor; the response's per-article enforcement date restates
/// it and is not a second observation. The earlier record said `target=law`
/// and in force 2025-07-01; that endpoint returns the latest **promulgated**
/// text, which is how a not-yet-effective rounding clause reached a record in
/// this crate once already. Re-read under eflaw the text is identical but the
/// anchor is not: the article moved to a 2026-01-01 slice.
///
/// The two paragraphs this function implements, verbatim (in translation):
///
/// * Paragraph 1 "The standard monthly income under Article 3(1) item 5 of the
///   Act shall be, within the range of the lower limit and upper limit in the
///   following items, … the amount obtained by **discarding any amount below
///   1,000 won** from the declared monthly income"
/// * Paragraph 5 "Where the monthly income declared by the employer or the
///   subscriber is … less than the publicly notified lower limit, that lower
///   limit, and where it is … more than the upper limit, that upper limit,
///   shall be the standard monthly income"
///
/// # The article that decides the order
///
/// **Paragraph 5.** The band comparison is made on the declared **monthly
/// income** — the figure as declared, before any truncation — and when it falls
/// outside the band the answer is the public-notice bound *itself*, not a
/// truncated bound. Truncation (paragraph 1) therefore governs only inside the
/// band. That is written here as the statute's own two steps rather than as a
/// composed clamp/truncate pair, because either composition order merely
/// *happens* to agree today: paragraph 1 items 1 and 2 both end "in this case,
/// amounts below 10,000 won are rounded", so every bound is a 10,000-won —
/// hence a 1,000-won — multiple, and on such bounds truncate-then-clamp and
/// clamp-then-truncate are identical.
/// `the_truncate_clamp_order_is_unobservable_only_because_every_band_bound_is_a_10_000_multiple`
/// pins that and fails the day a public notice breaks it.
pub(super) fn national_pension_standard_income(declared_won: i64, limit: MonthlyBaseLimit) -> i64 {
    if declared_won < limit.minimum_won {
        limit.minimum_won
    } else if declared_won > limit.maximum_won {
        limit.maximum_won
    } else {
        declared_won - declared_won % 1_000
    }
}

/// What the premium is taken on. A stated base of 0 is no declared income: the person is not
/// insured, so nothing is taken and the lower limit does not apply. Unstated, it is the pay.
pub(super) fn national_pension_basis(
    declared_won: Option<i64>,
    remuneration_won: i64,
    limit: MonthlyBaseLimit,
) -> i64 {
    match declared_won {
        Some(0) => 0,
        declared => national_pension_standard_income(declared.unwrap_or(remuneration_won), limit),
    }
}

/// The pension of somebody who goes on of their own will after 60. Nobody pays half of it for them, so it is the whole
/// rate at once, twice the half on file, cut to 10 won (National Pension Act art. 88(4) and 117).
pub fn whole_national_pension_won(
    declared_won: Option<i64>,
    remuneration_won: i64,
    day: Date,
) -> Result<i64, KernelError> {
    let half = contribution_rate_on(ContributionCode::NationalPension, day)?;
    let whole = StatutoryRate {
        rate_num: 2 * half.rate_num,
        ..half
    };
    let limit = national_pension_limit_on(day)?;
    let basis_won = national_pension_basis(declared_won, remuneration_won, limit);
    statutory_component(day, whole, "", Some(basis_won))?
        .employee_won
        .ok_or_else(|| KernelError::internal("the whole pension has no rounding rule"))
}

/// The monthly income from which somebody under 60 hours a month is insured all the same: the amount the minister
/// sets under art. 2 no. 4 (d) of the Enforcement Decree of the National Pension Act.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PensionIncomeThreshold {
    pub period: EffectivePeriod,
    pub amount_won: i64,
    pub source_url: &'static str,
    pub retrieved_on: Date,
    /// The minister's notice itself has not been read, only what the pension service says of it.
    pub provisional: bool,
}

#[must_use]
pub fn national_pension_income_thresholds() -> Vec<PensionIncomeThreshold> {
    // Set anew every three years, counted from 2022-07-01; it stayed the same in 2025.
    vec![PensionIncomeThreshold {
        period: EffectivePeriod::new(date!(2022 - 01 - 01), Some(date!(2028 - 07 - 01))),
        amount_won: 2_200_000,
        source_url: "https://nps.or.kr/pnsinfo/ntpsklg/getOHAF0016M0.do",
        retrieved_on: date!(2026 - 12 - 28),
        provisional: true,
    }]
}

pub fn national_pension_income_threshold_on(
    day: Date,
) -> Result<PensionIncomeThreshold, KernelError> {
    national_pension_income_thresholds()
        .into_iter()
        .find(|threshold| threshold.period.contains(day))
        .ok_or_else(|| {
            KernelError::validation(format!("missing pension income threshold for {day}"))
        })
}
