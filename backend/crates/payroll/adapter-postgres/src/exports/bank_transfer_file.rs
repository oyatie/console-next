// SPDX-License-Identifier: LicenseRef-Proprietary
//! The bank file recorded for a run's submission: what it pays, line by line, the account version
//! each line pays, and how PAID and a later download are judged against it. It holds no number.

use std::collections::HashMap;

use console_kernel_core::KernelError;
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::bank_transfer::{BankTransferBatch, BankTransferExclusion, BankTransferSummary};
use crate::lifecycle::LifecycleError;

impl BankTransferBatch {
    /// The lines and nets this file pays, and the account version each pays, in line order: what
    /// a bank submission records. It holds no number.
    #[must_use]
    pub fn transfer_record(&self) -> Value {
        let mut lines: Vec<(Uuid, i64, Option<&str>)> = self
            .items
            .iter()
            .map(|i| (i.line_id, i.net_pay_won, i.account_version.as_deref()))
            .collect();
        lines.sort_unstable();
        Value::Array(
            lines
                .into_iter()
                .map(|(line_id, net, version)| {
                    let mut line = serde_json::json!({ "line_id": line_id, "net_pay_won": net });
                    if let Some(version) = version {
                        line["account_version"] = Value::from(version);
                    }
                    line
                })
                .collect(),
        )
    }

    /// What PAID attests against the file submitted to the bank: `None` when a line it paid no
    /// longer has that net, else the approved net it left unpaid. Whom the file paid is not judged
    /// again: the payment happened, whatever became of the accounts since.
    #[must_use]
    pub fn outstanding_after(&self, submitted: &Value) -> Option<i128> {
        let nets: HashMap<String, Option<i64>> = self
            .items
            .iter()
            .map(|i| (i.line_id.to_string(), Some(i.net_pay_won)))
            .chain(
                self.excluded
                    .iter()
                    .map(|e| (e.line_id.to_string(), e.net_pay_won)),
            )
            .collect();
        let paid = record_lines(submitted)?;
        if paid
            .iter()
            .any(|(line, net, _)| nets.get(*line) != Some(&Some(*net)))
        {
            return None;
        }
        Some(
            nets.iter()
                .filter(|(line, _)| !paid.iter().any(|(paid, _, _)| paid == line))
                .filter_map(|(_, net)| *net)
                .filter(|net| *net > 0)
                .map(i128::from)
                .sum(),
        )
    }
}

impl BankTransferBatch {
    /// The run's bank card once a file went to the bank: what `submitted` paid, and the approved
    /// net it left unpaid, whatever the accounts say now. A line it left out keeps today's reason
    /// for being unpaid, or `NOT_IN_SUBMITTED_FILE` when today's file would pay it.
    ///
    /// # Errors
    /// A recorded file that does not read as one, or a total out of range.
    pub fn summary_after(self, submitted: &Value) -> Result<BankTransferSummary, LifecycleError> {
        let unreadable =
            || LifecycleError::InvalidState("the submitted bank file is unreadable".to_owned());
        let paid = record_lines(submitted).ok_or_else(unreadable)?;
        let in_file = |line: Uuid| paid.iter().any(|(id, _, _)| *id == line.to_string());
        let left_out = self.items.into_iter().map(|i| BankTransferExclusion {
            line_id: i.line_id,
            employee_id: i.employee_id,
            employee_name: i.employee_name,
            reason: "NOT_IN_SUBMITTED_FILE",
            net_pay_won: Some(i.net_pay_won),
        });
        let unpaid: Vec<BankTransferExclusion> = self
            .excluded
            .into_iter()
            .chain(left_out)
            .filter(|e| e.net_pay_won.is_some_and(|net| net > 0) && !in_file(e.line_id))
            .collect();
        let sum = |nets: &mut dyn Iterator<Item = i64>| {
            i64::try_from(nets.map(i128::from).sum::<i128>()).map_err(|_| unreadable())
        };
        Ok(BankTransferSummary {
            transfer_count: paid.len(),
            total_transfer_won: sum(&mut paid.iter().map(|(_, net, _)| *net))?,
            outstanding_won: sum(&mut unpaid.iter().filter_map(|e| e.net_pay_won))?,
            unpaid,
        })
    }
}

/// Each line of a recorded file: its id, net and the account version it paid, where recorded.
fn record_lines(file: &Value) -> Option<Vec<(&str, i64, Option<&str>)>> {
    file.as_array()?
        .iter()
        .map(|line| {
            Some((
                line.get("line_id")?.as_str()?,
                line.get("net_pay_won")?.as_i64()?,
                line.get("account_version").and_then(Value::as_str),
            ))
        })
        .collect()
}

/// Whether two recorded files pay the same lines the same nets to the same account versions. A
/// file recorded before versions were kept is compared on its lines and nets.
#[must_use]
pub fn same_transfer(a: &Value, b: &Value) -> bool {
    match (record_lines(a), record_lines(b)) {
        (Some(mut a), Some(mut b)) => {
            a.sort_unstable();
            b.sort_unstable();
            a.len() == b.len()
                && a.iter().zip(&b).all(|(x, y)| {
                    x.0 == y.0 && x.1 == y.1 && (x.2.is_none() || y.2.is_none() || x.2 == y.2)
                })
        }
        _ => false,
    }
}

/// Takes the run for a bank file, so a download and the bank submission go in turn, and holds the
/// accounts of the run's people while the file is read, so the batch and the numbers it opens
/// are one version of each account.
///
/// # Errors
/// Database errors.
pub async fn hold_for_bank_file_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<(), LifecycleError> {
    sqlx::query("SELECT 1 FROM payroll_draft_runs WHERE id = $1 FOR UPDATE")
        .bind(run_id)
        .execute(tx.as_mut())
        .await?;
    sqlx::query(
        "SELECT 1 FROM employee_bank_accounts b \
           JOIN payroll_draft_lines l ON l.org_id = b.org_id AND l.employee_id = b.employee_id \
          WHERE l.run_id = $1 FOR SHARE OF b",
    )
    .bind(run_id)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// Records `batch` as the file downloaded for the bank: what a bank submission then attests. A
/// different file already recorded stays unless `replace` says the earlier one never reached the
/// bank, or the submission could attest a file the bank never received. The file of a
/// submission the bank refused paid nothing, so the first download after the refusal replaces it
/// and is then the one a different file is refused for; one not downloaded again is resubmitted,
/// and attested, as it was.
///
/// # Errors
/// 409 `bank_transfer_file_recorded` for a different file already recorded; database errors.
pub async fn record_bank_transfer_file_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    batch: &BankTransferBatch,
    replace: bool,
) -> Result<(), LifecycleError> {
    let record = batch.transfer_record();
    let recorded: Option<Value> = sqlx::query_scalar(
        "SELECT bank_transfer_file FROM payroll_draft_runs WHERE id = $1 FOR UPDATE",
    )
    .bind(batch.run_id)
    .fetch_one(tx.as_mut())
    .await?;
    // A refused submission frees one download, even one that pays exactly what it did: this
    // download takes it, so the next different file asks.
    let refused = sqlx::query(
        "UPDATE payroll_disbursements SET submitted_transfer = NULL, updated_at = now() \
         WHERE run_id = $1 AND status IN ('FAILED', 'SCHEDULED') AND submitted_transfer IS NOT NULL",
    )
    .bind(batch.run_id)
    .execute(tx.as_mut())
    .await?
    .rows_affected()
        > 0;
    if !replace && !refused && recorded.is_some_and(|file| !same_transfer(&file, &record)) {
        return Err(LifecycleError::Refused(
            KernelError::conflict(
                "a different bank file was already downloaded for this run; replace it only if \
                 that file did not go to the bank",
            )
            .with_code("bank_transfer_file_recorded"),
        ));
    }
    sqlx::query("UPDATE payroll_draft_runs SET bank_transfer_file = $2 WHERE id = $1")
        .bind(batch.run_id)
        .bind(record)
        .execute(tx.as_mut())
        .await?;
    Ok(())
}
