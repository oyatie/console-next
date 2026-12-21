// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "payroll_financial_integrity/contract_fallback.rs"]
mod contract_fallback;
#[path = "payroll_financial_integrity/fixture.rs"]
mod fixture;
#[path = "payroll_financial_integrity/health_provenance.rs"]
mod health_provenance;
#[path = "payroll_financial_integrity/retro_withholding_ledger.rs"]
mod retro_withholding_ledger;
