// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! End-to-end PostgreSQL integrity tests for retroactive calculation
//! invalidation, submission parity guards, Annex 2 withholding revalidation,
//! employer insurance GL journal verification, wage ledger period separation,
//! and import-base-first contract fallback precedence.

#[path = "payroll_financial_integrity/fixture.rs"]
mod fixture;
#[path = "payroll_financial_integrity/gl_and_contract.rs"]
mod gl_and_contract;
#[path = "payroll_financial_integrity/retro_withholding_ledger.rs"]
mod retro_withholding_ledger;
