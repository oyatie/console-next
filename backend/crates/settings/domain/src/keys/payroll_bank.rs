// SPDX-License-Identifier: LicenseRef-Proprietary
//! Payroll bank transfer keys: whether an account HR entered must be confirmed by the employee (on by default)
//! before payroll pays into it, and the layout of the transfer file.
macro_rules! payroll_bank { ([$($acc:tt)*] $($rest:tt)*) => { roster! { [$($acc)*
    PayrollBankTransferRequireConfirmation => "payroll.bank_transfer.require_confirmation" = D::bool(true, Lower);
    PayrollBankTransferFormat => "payroll.bank_transfer.format" = D::code(BANK_TRANSFER_FORMATS, "GENERIC_CSV", Neutral);
] $($rest)* } }; }
