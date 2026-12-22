// SPDX-License-Identifier: LicenseRef-Proprietary
//! Statutory wage ledger and generic bank transfer exports (zero GL export).

pub mod bank_transfer;
pub mod bank_transfer_file;
pub mod ledger_deductions;
pub mod wage_ledger;

pub use bank_transfer::{
    BankTransferBatch, BankTransferExclusion, BankTransferItem, BankTransferSummary,
    load_bank_transfer_batch_in_tx,
};
pub use bank_transfer_file::{
    hold_for_bank_file_in_tx, record_bank_transfer_file_in_tx, same_transfer,
};
pub use ledger_deductions::{LedgerDeductions, itemize_ledger_deductions};
pub use wage_ledger::{
    WageLedgerReport, WageLedgerRow, compute_other_allowance_won, load_wage_ledger_in_tx,
    mask_birth_date,
};

use sha2::{Digest, Sha256};

/// Run statuses whose wage ledger and bank transfer file may be exported.
pub const EXPORTABLE_STATUSES: [&str; 4] = ["APPROVED", "DISBURSEMENT_SCHEDULED", "PAID", "ISSUED"];

/// Returns the lowercase hex SHA-256 digest of an exported payload for audit
/// provenance.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}
