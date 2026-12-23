// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::{
    ContributionBasis, Rounding, ShareRule, StatutoryComponent, StatutoryRate, checked_i128_to_i64,
    checked_mul_i128, health_premium_band_on,
};
use console_kernel_core::KernelError;
use time::Date;

pub(crate) fn statutory_component(
    day: Date,
    rate: StatutoryRate,
    label_ko: &'static str,
    basis_won: Option<i64>,
) -> Result<StatutoryComponent, KernelError> {
    let code = rate.code;
    let rate_is_ingested = rate.basis != ContributionBasis::IndustryTariff;
    let mut blocked_by: Option<&'static str> = None;
    let mut provisional = rate.provisional;
    let total_won = match basis_won {
        None => None,
        Some(basis_won) => {
            let raw = checked_mul_i128(basis_won, rate.rate_num)? / i128::from(rate.rate_den);
            match rate.total_rounding.apply(raw) {
                Ok(rounded) if rate.clamp_required => match health_premium_band_on(day) {
                    Ok(band) => {
                        // A carried-forward band can move either bound, so every amount it checks is provisional.
                        provisional |= band.provisional;
                        Some(checked_i128_to_i64(rounded.clamp(
                            i128::from(band.floor_won),
                            i128::from(band.cap_won),
                        ))?)
                    }
                    Err(_) => {
                        blocked_by = Some("HEALTH_PREMIUM_BAND_MISSING");
                        None
                    }
                },
                Ok(rounded) => Some(checked_i128_to_i64(rounded)?),
                Err(question_id) => {
                    blocked_by = Some(question_id);
                    None
                }
            }
        }
    };

    let employer_only = matches!(rate.employee_share, ShareRule::EmployerOnly);
    let employee_won = match (total_won, rate.employee_share) {
        (_, ShareRule::EmployerOnly) => None,
        (Some(total), ShareRule::WholeOfRate) => Some(total),
        (Some(total), ShareRule::Half { rounding }) => {
            match rounding.apply(i128::from(total) * 50 / 100) {
                Ok(share) => Some(checked_i128_to_i64(share)?),
                Err(question_id) => {
                    blocked_by = Some(question_id);
                    None
                }
            }
        }
        (None, _) => None,
    };
    let employer_won = match (total_won, employee_won, rate.employee_share) {
        (Some(total), Some(employee), ShareRule::Half { .. }) => Some(total - employee),
        _ => None,
    };

    Ok(StatutoryComponent {
        code,
        label_ko,
        basis: rate.basis,
        basis_won,
        rate_num: rate_is_ingested.then_some(rate.rate_num),
        rate_den: rate_is_ingested.then_some(rate.rate_den),
        total_won,
        employee_won,
        employer_won,
        employer_only,
        blocked_by,
        total_rounding_unit: rounding_unit_label(rate.total_rounding),
        employee_rounding_unit: match rate.employee_share {
            ShareRule::Half { rounding } => rounding_unit_label(rounding),
            ShareRule::WholeOfRate => rounding_unit_label(rate.total_rounding),
            ShareRule::EmployerOnly => "NOT_APPLICABLE",
        },
        instrument: rate.instrument,
        share_instrument: rate.share_instrument,
        provenance: rate.provenance,
        provisional,
    })
}

fn rounding_unit_label(rounding: Rounding) -> &'static str {
    match rounding {
        Rounding::Resolved { unit, .. } | Rounding::Assumed { unit, .. } => unit.as_str(),
        Rounding::Unresolved { question_id, .. } => question_id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ContributionCode, StatutoryInsuranceInput, contribution_rate_on, minimum_wage_on};
    use time::macros::date;

    fn draft_on(pay_date: Date, assessment: Date, wage: i64) -> crate::StatutoryInsuranceDraft {
        crate::build_statutory_insurance_draft_for_assessment(
            &StatutoryInsuranceInput {
                pay_date,
                monthly_remuneration_won: wage,
                pension_standard_monthly_income_won: None,
                monthly_standard_hours: Some(209.into()),
            },
            assessment,
        )
        .unwrap()
    }

    fn part(draft: &crate::StatutoryInsuranceDraft, code: ContributionCode) -> &StatutoryComponent {
        draft.components.iter().find(|c| c.code == code).unwrap()
    }

    #[test]
    fn january_2027_computes_and_marks_carried_forward_lines_provisional() {
        let day = date!(2027 - 01 - 10);
        let pension = contribution_rate_on(ContributionCode::NationalPension, day).unwrap();
        assert_eq!((pension.rate_num, pension.rate_den), (500, 10_000));
        assert!(!pension.provisional);
        let health = contribution_rate_on(ContributionCode::HealthInsurance, day).unwrap();
        assert_eq!((health.rate_num, health.rate_den), (719, 10_000));
        assert!(!health.provisional, "the 2027 health rate is promulgated");
        assert_eq!(minimum_wage_on(day).unwrap().hourly_won, 10_700);

        let draft = draft_on(day, day, 3_000_000);
        let health = part(&draft, ContributionCode::HealthInsurance);
        // 3,000,000 × 719/10,000 = 215,700; the carried-forward band decides it.
        assert_eq!(
            (health.total_won, health.employee_won, health.employer_won),
            (Some(215_700), Some(107_850), Some(107_850))
        );
        assert!(health.provisional);
        let care = part(&draft, ContributionCode::LongTermCare);
        // 215,700 × 1,314/10,000 = 28,342.98 → 28,340; half 14,170.
        assert_eq!(
            (care.total_won, care.employee_won, care.employer_won),
            (Some(28_340), Some(14_170), Some(14_170))
        );
        assert!(care.provisional);
        let employment = part(&draft, ContributionCode::EmploymentUnemployment);
        assert_eq!(employment.employee_won, Some(27_000));
        assert!(employment.provisional);
        assert!(!part(&draft, ContributionCode::NationalPension).provisional);
        assert!(!part(&draft, ContributionCode::IndustrialAccident).provisional);
        assert!(draft.total_employee_insurance_won.is_some());
    }

    #[test]
    fn a_december_2026_assessment_paid_in_january_2027_marks_only_employment_provisional() {
        let draft = draft_on(date!(2027 - 01 - 05), date!(2026 - 12 - 31), 3_000_000);
        let care = part(&draft, ContributionCode::LongTermCare);
        assert_eq!(care.rate_num, Some(1_314));
        assert!(!care.provisional);
        assert!(!part(&draft, ContributionCode::HealthInsurance).provisional);
        assert!(!part(&draft, ContributionCode::NationalPension).provisional);
        assert!(part(&draft, ContributionCode::EmploymentUnemployment).provisional);

        let line = crate::build_line_calculation_for_assessment(
            crate::LineCalculationInput {
                pay_date: date!(2027 - 01 - 05),
                gross_won: 3_000_000,
                taxable_won: None,
                pension_standard_monthly_income_won: None,
                tax_row: crate::VerifiedNtsTaxRow {
                    table_version: "v1".to_owned(),
                    monthly_income_tax_won: 0,
                    local_income_tax_won: 0,
                },
            },
            date!(2026 - 12 - 31),
        )
        .unwrap();
        let provisional: Vec<_> = line
            .lines
            .iter()
            .filter(|d| d.provisional)
            .map(|d| d.code)
            .collect();
        assert_eq!(provisional, [crate::DeductionCode::EmploymentInsurance]);
    }

    #[test]
    fn the_last_2026_day_and_the_first_2028_day_bound_the_provisional_year() {
        let december = draft_on(date!(2026 - 12 - 31), date!(2026 - 12 - 31), 3_000_000);
        assert!(december.components.iter().all(|c| !c.provisional));
        assert!(
            contribution_rate_on(ContributionCode::LongTermCare, date!(2028 - 01 - 01)).is_err()
        );
        assert!(health_premium_band_on(date!(2028 - 01 - 01)).is_err());
    }

    #[test]
    fn a_wage_at_the_band_edges_is_clamped_and_provisional_in_2027() {
        let day = date!(2027 - 01 - 10);
        // 280,389 × 719/10,000 = 20,159.96 → 20,150 → lifted to the 20,160 floor.
        let low = draft_on(day, day, 280_389);
        let health = part(&low, ContributionCode::HealthInsurance);
        assert_eq!(health.total_won, Some(20_160));
        assert_eq!(
            (health.employee_won, health.employer_won),
            (Some(10_080), Some(10_080))
        );
        assert!(health.provisional);
        let high = draft_on(day, day, 200_000_000);
        let health = part(&high, ContributionCode::HealthInsurance);
        assert_eq!(health.total_won, Some(9_183_480));
        assert_eq!(
            (health.employee_won, health.employer_won),
            (Some(4_591_740), Some(4_591_740))
        );
        assert!(health.provisional);
    }

    #[test]
    fn band_boundaries_fail_closed_and_the_2026_floor_is_preserved() {
        assert!(health_premium_band_on(date!(2025 - 12 - 31)).is_err());
        assert!(
            !health_premium_band_on(date!(2026 - 01 - 01))
                .unwrap()
                .provisional
        );
        assert!(
            !health_premium_band_on(date!(2026 - 12 - 31))
                .unwrap()
                .provisional
        );
        let carried = health_premium_band_on(date!(2027 - 01 - 01)).unwrap();
        assert!(carried.provisional);
        assert_eq!((carried.floor_won, carried.cap_won), (20_160, 9_183_480));
        let health =
            contribution_rate_on(ContributionCode::HealthInsurance, date!(2026 - 12 - 31)).unwrap();
        let line =
            statutory_component(date!(2026 - 12 - 31), health, "건강보험", Some(200_000)).unwrap();
        assert_eq!(line.total_won, Some(20_160));
        assert_eq!(line.blocked_by, None);
        assert!(!line.provisional);
    }
}
