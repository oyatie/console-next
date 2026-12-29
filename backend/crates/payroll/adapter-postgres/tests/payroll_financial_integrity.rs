// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "payroll_financial_integrity/after_sixty.rs"]
mod after_sixty;
#[path = "payroll_financial_integrity/approval_step_once.rs"]
mod approval_step_once;
#[path = "payroll_financial_integrity/birth_date_missing.rs"]
mod birth_date_missing;
#[path = "payroll_financial_integrity/contract_employment.rs"]
mod contract_employment;
#[path = "payroll_financial_integrity/contract_fallback.rs"]
mod contract_fallback;
#[path = "payroll_financial_integrity/first_month.rs"]
mod first_month;
#[path = "payroll_financial_integrity/fixture.rs"]
mod fixture;
#[path = "payroll_financial_integrity/health_provenance.rs"]
mod health_provenance;
#[path = "payroll_financial_integrity/overtime_question_open.rs"]
mod overtime_question_open;
#[path = "payroll_financial_integrity/pension_answers_last.rs"]
mod pension_answers_last;
#[path = "payroll_financial_integrity/pension_not_insured.rs"]
mod pension_not_insured;
#[path = "payroll_financial_integrity/premiums_by_date.rs"]
mod premiums_by_date;
#[path = "payroll_financial_integrity/retro_withholding_ledger.rs"]
mod retro_withholding_ledger;
#[path = "payroll_financial_integrity/wage_source_kind.rs"]
mod wage_source_kind;
