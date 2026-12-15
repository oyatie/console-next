// SPDX-License-Identifier: LicenseRef-Proprietary
//! Ordinary insured employees' employer premiums, assessed by insurance month.
//! Sources: Collection Act arts. 13, 15, 16-3, Enforcement Decree art. 12,
//! and MOEL Notice 2025-91 (2026 industry and commuting tariffs).
use console_kernel_core::KernelError;
use serde::{Deserialize, Serialize};
use time::Date;

pub const EMPLOYMENT_SOURCE: &str =
    "https://www.law.go.kr/lsLinkCommonInfo.do?lsJoLnkSeq=1031431095";
pub const ACCIDENT_SOURCE: &str =
    "https://www.moel.go.kr/info/lawinfo/instruction/view.do?bbs_seq=20251201757";

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EmployerClass {
    Below150,
    PrioritySupport150Plus,
    NonPriority150To999,
    NonPriority1000PlusOrPublic,
}

impl EmployerClass {
    fn ppm(self) -> u32 {
        match self {
            Self::Below150 => 2_500,
            Self::PrioritySupport150Plus => 4_500,
            Self::NonPriority150To999 => 6_500,
            Self::NonPriority1000PlusOrPublic => 8_500,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "method",
    rename_all = "SCREAMING_SNAKE_CASE",
    deny_unknown_fields
)]
pub enum EmploymentAssessment {
    Published {
        assessment_base_won: i64,
        employer_class: EmployerClass,
    },
    AgencyAmount {
        assessed_amount_won: i64,
    },
    Exempt,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "method",
    rename_all = "SCREAMING_SNAKE_CASE",
    deny_unknown_fields
)]
pub enum AccidentAssessment {
    Published {
        assessment_base_won: i64,
        industry_code: String,
        commuting_covered: bool,
    },
    Individual {
        assessment_base_won: i64,
        industry_code: String,
        commuting_covered: bool,
        /// Industry component after the agency's individual adjustments, excluding the commuting rate.
        assigned_industry_rate_ppm: u32,
    },
    AgencyAmount {
        assessed_amount_won: i64,
    },
    Exempt,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct EmployerPremium {
    pub method: String,
    pub assessment_base_won: Option<i64>,
    pub rate_ppm: Option<u32>,
    pub commuting_rate_ppm: Option<u32>,
    pub amount_won: Option<i64>,
    pub industry_code: Option<String>,
    pub employer_class: Option<EmployerClass>,
    pub requires_agency_amount: bool,
    pub statutory_source: String,
    /// A rate carried forward into a year whose notice is not yet issued.
    /// Agency amounts and exemptions are never provisional.
    #[serde(default)]
    pub provisional: bool,
}

impl EmployerPremium {
    fn assessed(method: &str, amount: i64, statutory_source: &str) -> Result<Self, KernelError> {
        if amount < 0 {
            return Err(KernelError::validation(
                "employer premium cannot be negative",
            ));
        }
        Ok(Self {
            method: method.into(),
            assessment_base_won: None,
            rate_ppm: None,
            commuting_rate_ppm: None,
            amount_won: Some(amount),
            industry_code: None,
            employer_class: None,
            requires_agency_amount: false,
            statutory_source: statutory_source.into(),
            provisional: false,
        })
    }

    fn rated(method: &str, base: i64, ppm: u32, source: &str) -> Result<Self, KernelError> {
        if base < 0 {
            return Err(KernelError::validation(
                "verified monthly assessment base cannot be negative",
            ));
        }
        let numerator = i128::from(base) * i128::from(ppm);
        // A monthly agency charge aggregates individual bases. A fractional or sub-ten-won
        // result needs its verified allocation before it can be presented as a final amount.
        let exact = numerator % 10_000_000 == 0;
        let mut value = Self::assessed(method, 0, source)?;
        value.assessment_base_won = Some(base);
        value.rate_ppm = Some(ppm);
        value.amount_won = exact
            .then(|| i64::try_from(numerator / 1_000_000))
            .transpose()
            .map_err(|_| KernelError::validation("employer premium overflow"))?;
        value.requires_agency_amount = !exact;
        Ok(value)
    }
}

impl EmploymentAssessment {
    pub fn premium(&self, date: Date) -> Result<EmployerPremium, KernelError> {
        verify_year(date)?;
        match self {
            Self::Published {
                assessment_base_won,
                employer_class,
            } => {
                let mut p = EmployerPremium::rated(
                    "PUBLISHED",
                    *assessment_base_won,
                    employer_class.ppm(),
                    EMPLOYMENT_SOURCE,
                )?;
                p.employer_class = Some(*employer_class);
                p.provisional = carried_forward(date);
                Ok(p)
            }
            Self::AgencyAmount {
                assessed_amount_won,
            } => {
                EmployerPremium::assessed("AGENCY_AMOUNT", *assessed_amount_won, EMPLOYMENT_SOURCE)
            }
            Self::Exempt => EmployerPremium::assessed("EXEMPT", 0, EMPLOYMENT_SOURCE),
        }
    }
}

impl AccidentAssessment {
    pub fn premium(&self, date: Date) -> Result<EmployerPremium, KernelError> {
        verify_year(date)?;
        let (base, industry, commuting, assigned) = match self {
            Self::Published {
                assessment_base_won,
                industry_code,
                commuting_covered,
            } => (
                *assessment_base_won,
                industry_code,
                *commuting_covered,
                None,
            ),
            Self::Individual {
                assessment_base_won,
                industry_code,
                commuting_covered,
                assigned_industry_rate_ppm,
            } => (
                *assessment_base_won,
                industry_code,
                *commuting_covered,
                Some(*assigned_industry_rate_ppm),
            ),
            Self::AgencyAmount {
                assessed_amount_won,
            } => {
                return EmployerPremium::assessed(
                    "AGENCY_AMOUNT",
                    *assessed_amount_won,
                    ACCIDENT_SOURCE,
                );
            }
            Self::Exempt => return EmployerPremium::assessed("EXEMPT", 0, ACCIDENT_SOURCE),
        };
        let published = accident_tariff_2026(industry).ok_or_else(|| {
            KernelError::validation("unrecognized 2026 workers compensation industry code")
        })?;
        // Art. 15(2) caps an individual experience increase at half of the
        // industry rate. A different agency treatment can use the notice amount.
        if assigned.is_some_and(|rate| rate == 0 || rate > published * 3 / 2) {
            return Err(KernelError::validation(
                "invalid individually assigned industry rate",
            ));
        }
        let industry_rate = assigned.unwrap_or(published);
        let commute_ppm = if commuting { 600 } else { 0 };
        let total = industry_rate
            .checked_add(commute_ppm)
            .ok_or_else(|| KernelError::validation("agency rate exceeds supported range"))?;
        let mut p = EmployerPremium::rated(
            if assigned.is_some() {
                "INDIVIDUAL"
            } else {
                "PUBLISHED"
            },
            base,
            total,
            ACCIDENT_SOURCE,
        )?;
        p.industry_code = Some(industry.clone());
        p.commuting_rate_ppm = Some(commute_ppm);
        p.provisional = carried_forward(date);
        Ok(p)
    }
}

fn verify_year(day: Date) -> Result<(), KernelError> {
    if matches!(day.year(), 2026 | 2027) {
        Ok(())
    } else {
        Err(KernelError::validation(
            "employer insurance schedule is qualified for 2026 and 2027 assessment months",
        )
        .with_code("employer_insurance_year_unsupported"))
    }
}

/// 2027 reuses the 2026 rates until its decree and tariff notice are issued.
fn carried_forward(day: Date) -> bool {
    day.year() == 2027
}

/// MOEL Notice 2025-91 annex. Industry identifiers are from its business examples.
fn accident_tariff_2026(code: &str) -> Option<u32> {
    let per_thousand = match code {
        "100" => 185,
        "103" => 57,
        "200" => 16,
        "202" => 11,
        "204" => 20,
        "206" => 9,
        "209" => 13,
        "210" => 7,
        "218" => 13,
        "219" => 10,
        "224" => 6,
        "226" => 24,
        "229" => 12,
        "300" => 7,
        "400" => 35,
        "500" => 8,
        "501" => 18,
        "510" => 9,
        "600" => 58,
        "700" => 27,
        "800" => 20,
        "901" => 8,
        "905" => 8,
        "907" => 6,
        "910" => 8,
        "911" => 7,
        "913" => 9,
        "000" => 5,
        "OVERSEAS_DISPATCH" => 14,
        _ => return None,
    };
    Some(per_thousand * 1_000)
}
