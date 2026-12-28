// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::{
    DeductionCode, DeductionLine, VerifiedNtsTaxRow, deduction_totals, employee_deduction_lines,
    nts_source, whole_national_pension_won,
};
use console_kernel_core::KernelError;
use time::Date;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineCalculationInput {
    pub pay_date: Date,
    pub gross_won: i64,
    /// Remuneration subject to statutory 4-insurance calculation (excluding
    /// tax-exempt allowances such as capped meal allowance). When `None`,
    /// defaults to `gross_won`.
    pub taxable_won: Option<i64>,
    pub pension_standard_monthly_income_won: Option<i64>,
    pub tax_row: VerifiedNtsTaxRow,
}

/// One employee's draft deduction breakdown for persistence in
/// `payroll_line_calculations`. Always a DRAFT: the release gate
/// ([`crate::validate_release_gate`]) is what makes a stored calculation payable,
/// never this function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineCalculation {
    pub gross_won: i64,
    pub lines: Vec<DeductionLine>,
    pub total_employee_deductions_won: i64,
    pub net_won: i64,
    pub tax_table_version: String,
}

/// [`crate::build_employee_payroll_draft`] for a source-materialized tax row: same
/// statutory 4-insurance math from the in-crate verified rate tables, income
/// tax verbatim from the supplied verified NTS row. Refuses (like the draft
/// builder) to compute anything without that row.
pub fn build_line_calculation(input: LineCalculationInput) -> Result<LineCalculation, KernelError> {
    let assessment_date = input.pay_date;
    build_line_calculation_for_assessment(input, assessment_date)
}

/// The premium belongs to the assessment month even if the company pays in another month.
pub fn build_line_calculation_for_assessment(
    input: LineCalculationInput,
    assessment_date: Date,
) -> Result<LineCalculation, KernelError> {
    calculate(input, assessment_date, |_| PremiumShare::Own)
}

/// How much of a month's premium the pay bears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PremiumShare {
    Nothing,
    /// The person's own half.
    Own,
    /// The national pension of whoever goes on of their own will, with no employer to pay half of it.
    Whole,
}

impl LineCalculation {
    /// Pay that does not bear the usual half of every pension, health and long-term care premium. Employment insurance
    /// and tax stay on each amount paid.
    pub fn with_monthly_premiums(
        input: LineCalculationInput,
        assessment_date: Date,
        share: impl Fn(DeductionCode) -> PremiumShare,
    ) -> Result<Self, KernelError> {
        calculate(input, assessment_date, |code| {
            if code.is_monthly_premium() {
                share(code)
            } else {
                PremiumShare::Own
            }
        })
    }
}

fn calculate(
    input: LineCalculationInput,
    assessment_date: Date,
    share: impl Fn(DeductionCode) -> PremiumShare,
) -> Result<LineCalculation, KernelError> {
    if input.gross_won < 0 {
        return Err(KernelError::validation(
            "monthly remuneration must be non-negative",
        ));
    }
    if input.tax_row.monthly_income_tax_won < 0 || input.tax_row.local_income_tax_won < 0 {
        return Err(KernelError::validation(
            "NTS tax row amounts must be non-negative",
        ));
    }
    if input.tax_row.table_version.trim().is_empty() {
        return Err(KernelError::validation(
            "NTS tax table version must be supplied with the verified source row",
        ));
    }
    let insurance_basis_won = match input.taxable_won {
        Some(taxable) if taxable < 0 => {
            return Err(KernelError::validation(
                "taxable remuneration must be non-negative",
            ));
        }
        Some(taxable) if taxable > input.gross_won => {
            return Err(KernelError::validation(
                "taxable remuneration must not exceed gross wage",
            ));
        }
        Some(taxable) => taxable,
        None => input.gross_won,
    };

    let mut lines = employee_deduction_lines(
        input.pay_date,
        assessment_date,
        insurance_basis_won,
        input.pension_standard_monthly_income_won,
        input.tax_row.monthly_income_tax_won,
        input.tax_row.local_income_tax_won,
        nts_source().url,
    )?;
    for line in &mut lines {
        match share(line.code) {
            // No rate applied, so none can be confirmed later either.
            PremiumShare::Nothing => (line.amount_won, line.provisional) = (0, false),
            PremiumShare::Whole if line.code == DeductionCode::NationalPension => {
                line.amount_won = whole_national_pension_won(
                    input.pension_standard_monthly_income_won,
                    insurance_basis_won,
                    assessment_date,
                )?;
            }
            PremiumShare::Own | PremiumShare::Whole => {}
        }
    }
    let (total_employee_deductions_won, net_won) = deduction_totals(&lines, input.gross_won)?;

    Ok(LineCalculation {
        gross_won: input.gross_won,
        lines,
        total_employee_deductions_won,
        net_won,
        tax_table_version: input.tax_row.table_version,
    })
}

impl DeductionCode {
    /// Whether the premium is owed once a month, on the month's standard income.
    #[must_use]
    pub const fn is_monthly_premium(self) -> bool {
        matches!(
            self,
            Self::NationalPension | Self::HealthInsurance | Self::LongTermCare
        )
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NationalPension => "NATIONAL_PENSION",
            Self::HealthInsurance => "HEALTH_INSURANCE",
            Self::LongTermCare => "LONG_TERM_CARE",
            Self::EmploymentInsurance => "EMPLOYMENT_INSURANCE",
            Self::IncomeTax => "INCOME_TAX",
            Self::LocalIncomeTax => "LOCAL_INCOME_TAX",
        }
    }
}
