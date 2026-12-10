// SPDX-License-Identifier: LicenseRef-Proprietary
use console_payroll_domain::{
    ContributionBasis as B, ContributionCode, ShareRule as S, health_premium_band_on,
    health_premium_bands, minimum_wage_rates, national_pension_base_limits,
    simplified_withholding_table_instruments, statutory_contribution_rates,
};
use sqlx::PgPool;
use std::collections::BTreeSet;
use time::Date;

pub(super) async fn verify_seeded_statutory_rate_register(owner_pool: &PgPool) {
    let register_code = |code: ContributionCode| match code {
        ContributionCode::NationalPension => "NATIONAL_PENSION_EMPLOYEE",
        ContributionCode::HealthInsurance => "HEALTH_INSURANCE_TOTAL",
        ContributionCode::LongTermCare => "LONG_TERM_CARE_TOTAL",
        ContributionCode::EmploymentUnemployment => "EMPLOYMENT_INSURANCE_EMPLOYEE",
        ContributionCode::IndustrialAccident => "INDUSTRIAL_ACCIDENT_EMPLOYEE",
    };
    let rates = statutory_contribution_rates();
    let mut periods = Vec::new();
    for rate in &rates {
        if rate.code == ContributionCode::HealthInsurance {
            let band = health_premium_band_on(rate.period.from).ok();
            let stored: Option<(Option<i64>, Option<i64>)> = sqlx::query_as(
                "SELECT floor_won, cap_won FROM payroll_statutory_rates \
                 WHERE code = 'HEALTH_PREMIUM_BAND' AND effective_from <= $1 AND effective_to_exclusive > $1",
            )
            .bind(rate.period.from)
            .fetch_optional(owner_pool)
            .await
            .unwrap();
            assert_eq!(
                stored,
                band.map(|b| (Some(b.floor_won), Some(b.cap_won))),
                "band presence {}",
                rate.period.from
            );
        }
        let basis = match rate.basis {
            B::MonthlyStandardIncome => "PENSION_STANDARD_INCOME",
            B::MonthlyRemuneration => "MONTHLY_REMUNERATION",
            B::HealthInsurancePremium => "HEALTH_INSURANCE_PREMIUM",
            B::IndustryTariff => "INDUSTRY_TARIFF",
        };
        let bearer = match rate.employee_share {
            S::WholeOfRate => "EMPLOYEE_WHOLE",
            S::Half { .. } => "HALF_EACH",
            S::EmployerOnly => "EMPLOYER_ONLY",
        };
        periods.push((
            register_code(rate.code),
            rate.period,
            (Some(rate.rate_num), Some(rate.rate_den), None, None),
            (basis, bearer),
            rate.instrument,
            Some(rate.provenance),
            rate.provisional,
        ));
    }
    for band in national_pension_base_limits() {
        periods.push((
            "PENSION_STANDARD_INCOME_BAND",
            band.period,
            (None, None, Some(band.minimum_won), Some(band.maximum_won)),
            ("PENSION_STANDARD_INCOME", "NOT_APPLICABLE"),
            band.instrument,
            None,
            false,
        ));
    }
    for (period, band) in health_premium_bands() {
        periods.push((
            "HEALTH_PREMIUM_BAND",
            period,
            (None, None, Some(band.floor_won), Some(band.cap_won)),
            ("MONTHLY_REMUNERATION", "NOT_APPLICABLE"),
            band.instrument,
            None,
            band.provisional,
        ));
    }
    for wage in minimum_wage_rates() {
        periods.push((
            "MINIMUM_WAGE",
            wage.period,
            (
                None,
                None,
                Some(wage.hourly_won),
                Some(wage.monthly_209h_won),
            ),
            ("MONTHLY_REMUNERATION", "NOT_APPLICABLE"),
            wage.instrument,
            None,
            false,
        ));
    }
    for (period, instrument) in simplified_withholding_table_instruments() {
        periods.push((
            "SIMPLIFIED_WITHHOLDING_TABLE",
            period,
            (None, None, None, None),
            ("NOT_APPLICABLE", "NOT_APPLICABLE"),
            instrument,
            None,
            false,
        ));
    }
    let mut kernel_keys = BTreeSet::new();
    for (code, period, amounts, (basis, bearer), instrument, provenance, provisional) in periods {
        let from = period.from;
        assert!(
            kernel_keys.insert((code.to_string(), from)),
            "duplicate kernel period {code} {from}"
        );
        let row = sqlx::query_as::<
            _,
            (
                Option<Date>,
                Option<i64>,
                Option<i64>,
                Option<i64>,
                Option<i64>,
                String,
                String,
                String,
                Date,
                String,
                bool,
            ),
        >(
            "SELECT r.effective_to_exclusive, r.rate_num, r.rate_den, r.floor_won, r.cap_won, \
                    r.basis, r.bearer, r.promulgation_ko, r.enforced_on, \
                    COALESCE(p.provenance_ko, r.provenance_ko), \
                    COALESCE(p.provisional_override, r.provisional) \
             FROM payroll_statutory_rates r \
             LEFT JOIN LATERAL ( \
                 SELECT provenance_ko, provisional_override \
                 FROM payroll_statutory_rate_provenance \
                 WHERE country_code = COALESCE(r.country_code, 'KR') \
                   AND code = r.code AND effective_from = r.effective_from \
                 ORDER BY revision DESC LIMIT 1 \
             ) p ON TRUE \
             WHERE r.code = $1 AND r.effective_from = $2",
        )
        .bind(code)
        .bind(from)
        .fetch_optional(owner_pool)
        .await
        .unwrap()
        .unwrap_or_else(|| panic!("{code} {from}: missing DB period"));
        assert_eq!(
            (row.0, (row.1, row.2, row.3, row.4)),
            (period.to_exclusive, amounts),
            "{code} {from}"
        );
        assert_eq!(
            (
                row.5.as_str(),
                row.6.as_str(),
                row.7.as_str(),
                row.8,
                row.10
            ),
            (
                basis,
                bearer,
                instrument.promulgation_ko,
                instrument.enforced_on,
                provisional
            ),
            "{code} {from}"
        );
        if let Some(provenance) = provenance {
            assert_eq!(row.9, provenance, "{code} {from}");
        }
    }
    let db_keys: BTreeSet<(String, Date)> =
        sqlx::query_as("SELECT code, effective_from FROM payroll_statutory_rates")
            .fetch_all(owner_pool)
            .await
            .unwrap()
            .into_iter()
            .collect();
    assert_eq!(
        db_keys, kernel_keys,
        "every DB period must have a kernel period"
    );
}
