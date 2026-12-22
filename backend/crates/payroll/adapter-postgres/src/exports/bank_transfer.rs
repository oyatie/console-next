// SPDX-License-Identifier: LicenseRef-Proprietary
//! Bank transfer batch export for approved/scheduled/paid payroll runs.
//!
//! Excludes open-exception, blocked, uncalculated, zero-net and
//! missing-bank-attestation lines, each listed with its reason and net. A HELD
//! exception moves only its disputed amount to a later run, and the stored net
//! already leaves that amount out, so the rest of the line is paid. Holds no
//! account number: the transfer file opens the sealed accounts at generation.

use std::collections::HashMap;

use console_kernel_core::KernelError;
use serde::Serialize;
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use time::Date;
use uuid::Uuid;

use crate::lifecycle::LifecycleError;

#[derive(Debug, Clone, Serialize)]
pub struct BankTransferItem {
    pub line_id: Uuid,
    pub employee_id: Option<Uuid>,
    pub employee_number: Option<String>,
    pub employee_name: String,
    pub department: Option<String>,
    pub bank_account_registered: bool,
    /// The account's bank and last four digits, filled from the account store at export.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bank_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_last4: Option<String>,
    pub net_pay_won: i64,
    pub payment_memo: String,
    /// The version of the account the file pays (its `recorded_at`), kept in the file's record.
    #[serde(skip)]
    pub account_version: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BankTransferExclusion {
    pub line_id: Uuid,
    pub employee_id: Option<Uuid>,
    pub employee_name: String,
    pub reason: &'static str,
    /// The line's calculated net, when it has one: what this file does not pay.
    pub net_pay_won: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BankTransferBatch {
    pub run_id: Uuid,
    pub attribution_month: Option<String>,
    pub pay_date: Option<String>,
    pub run_status: String,
    pub currency: &'static str,
    pub batch_reference: String,
    pub transfer_count: usize,
    pub total_transfer_won: i64,
    pub excluded_count: usize,
    pub items: Vec<BankTransferItem>,
    pub excluded: Vec<BankTransferExclusion>,
}

/// What the run's bank transfer file pays and what it leaves unpaid, for the run detail.
#[derive(Debug, Clone, Serialize)]
pub struct BankTransferSummary {
    pub transfer_count: usize,
    pub total_transfer_won: i64,
    /// The approved net pay the file leaves unpaid.
    pub outstanding_won: i64,
    /// The lines left out with approved net pay, each with its reason.
    pub unpaid: Vec<BankTransferExclusion>,
}

impl BankTransferBatch {
    /// The file's totals and the people it leaves unpaid.
    pub fn summary(self) -> Result<BankTransferSummary, LifecycleError> {
        let outstanding_won = i64::try_from(self.outstanding_won())
            .map_err(|_| LifecycleError::InvalidState("outstanding net pay overflow".to_owned()))?;
        Ok(BankTransferSummary {
            transfer_count: self.transfer_count,
            total_transfer_won: self.total_transfer_won,
            outstanding_won,
            unpaid: self
                .excluded
                .into_iter()
                .filter(|e| e.net_pay_won.is_some_and(|net| net > 0))
                .collect(),
        })
    }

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

    /// The approved net pay this file leaves unpaid: every excluded line's positive net.
    #[must_use]
    pub fn outstanding_won(&self) -> i128 {
        self.excluded
            .iter()
            .filter_map(|e| e.net_pay_won)
            .filter(|net| *net > 0)
            .map(i128::from)
            .sum()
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
/// bank, or the submission could attest a file the bank never received.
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
    if !replace && recorded.is_some_and(|file| !same_transfer(&file, &record)) {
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

/// Whether the tenant pays an HR-entered account only once it is confirmed
/// (`payroll.bank_transfer.require_confirmation`).
async fn confirmation_required_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
) -> Result<bool, LifecycleError> {
    use console_platform_db::settings_read::{SettingKey, SettingValue, resolve_in_tx};
    let now: time::OffsetDateTime = sqlx::query_scalar("SELECT now()")
        .fetch_one(tx.as_mut())
        .await?;
    let key = SettingKey::PayrollBankTransferRequireConfirmation;
    let org = console_kernel_core::OrgId::from_uuid(org);
    let resolved = resolve_in_tx(tx.as_mut(), org, &[key], None, now)
        .await
        .map_err(|err| {
            LifecycleError::InvalidState(format!("bank transfer policy is unavailable: {err}"))
        })?;
    match resolved.get(&key) {
        Some(Ok(v)) => Ok(matches!(v.value, SettingValue::Bool(true))),
        _ => Err(LifecycleError::InvalidState(
            "bank transfer policy did not resolve".to_owned(),
        )),
    }
}

pub async fn load_bank_transfer_batch_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<BankTransferBatch, LifecycleError> {
    let run = sqlx::query(
        r#"
        SELECT id, org_id, to_char(attribution_month, 'YYYY-MM') AS attribution_month,
               pay_date, period_end, status
        FROM payroll_draft_runs
        WHERE id = $1
        "#,
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?
    .ok_or(LifecycleError::NotFound)?;

    let status: String = run.try_get("status")?;
    if !super::EXPORTABLE_STATUSES.contains(&status.as_str()) {
        return Err(LifecycleError::InvalidState(format!(
            "bank transfer export requires an APPROVED or later run (current status: {status})"
        )));
    }
    let attribution_month: Option<String> = run.try_get("attribution_month")?;
    let pay_date: Option<Date> = run.try_get("pay_date")?;
    let period_end: Date = run.try_get("period_end")?;
    let month_tag = attribution_month
        .clone()
        .unwrap_or_else(|| format!("{}-{:02}", period_end.year(), u8::from(period_end.month())));
    let confirmation_required = confirmation_required_in_tx(tx, run.try_get("org_id")?).await?;

    let rows = sqlx::query(
        r#"
        SELECT l.id AS line_id, l.employee_id, e.employee_number,
               l.employee_display_name AS employee_name,
               COALESCE(NULLIF(ou.attributes->>'name', ''), NULLIF(e.org_unit, '')) AS department,
               -- The sealed store decides, as it stands now: an account entered after the roster
               -- was taken counts, and the roster's boolean does not.
               b.bank_name, b.account_last4,
               to_char(b.recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS account_version,
               -- A change the employee reported is paid by no file until it is entered again or
               -- the employee confirms it, whatever the tenant's setting and the exit settlement.
               b.reported_at IS NOT NULL AS account_reported,
               -- A leaver's settlement destination, reviewed by HR, confirms the account on file
               -- when HR settled it (a leaver often cannot sign in): only that leaver's, only the
               -- version the settlement named, only one the employee has not reported, and only
               -- from a verifier who is another person than whoever entered the account.
               (b.confirmed_at IS NOT NULL OR (b.reported_at IS NULL AND EXISTS (
                   SELECT 1 FROM payroll_exit_payment_statements s
                   JOIN employee_exit_cases x ON x.org_id = s.org_id AND x.id = s.case_id
                   JOIN docs_evidence_objects d ON d.org_id = s.org_id AND d.id = s.destination_evidence_id
                   WHERE s.org_id = l.org_id AND s.run_id = l.run_id AND s.superseded_at IS NULL
                     AND x.employee_id = l.employee_id
                     AND s.account_recorded_at = b.recorded_at AND s.account_last4 = b.account_last4
                     AND public.console_independent_people(s.org_id, b.recorded_by, s.verified_by)
                     AND d.admissibility_status = 'ADMISSIBLE' AND d.disposed_at IS NULL
               ))) AS account_confirmed,
               l.calculation_status,
               c.net_won,
               EXISTS (
                   SELECT 1 FROM payroll_run_exceptions ex
                   WHERE ex.org_id = l.org_id AND ex.run_id = l.run_id
                     AND ex.status = 'OPEN'
                     AND (ex.line_id = l.id OR (ex.line_id IS NULL AND ex.employee_id = l.employee_id))
               ) AS has_open_exception
        FROM payroll_draft_lines l
        LEFT JOIN employees e ON e.org_id = l.org_id AND e.id = l.employee_id
        LEFT JOIN LATERAL (
            SELECT r.attributes
            FROM org_unit_revisions r
            WHERE r.org_id = e.org_id AND r.org_unit_id = e.org_unit_id
            ORDER BY r.version DESC
            LIMIT 1
        ) ou ON e.org_unit_id IS NOT NULL
        LEFT JOIN employee_bank_accounts b ON b.org_id = l.org_id AND b.employee_id = l.employee_id
        LEFT JOIN payroll_current_line_calculations c
          ON (c.org_id, c.run_id, c.line_id) = (l.org_id, l.run_id, l.id)
        WHERE l.run_id = $1 AND l.calculation_status <> 'VOID'
        ORDER BY l.employee_company, l.employee_display_name, l.id
        "#,
    )
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?;

    let mut items = Vec::new();
    let mut excluded = Vec::new();
    let mut total_transfer = 0i128;

    for row in &rows {
        let line_id: Uuid = row.try_get("line_id")?;
        let employee_id: Option<Uuid> = row.try_get("employee_id")?;
        let employee_name: String = row.try_get("employee_name")?;
        let calc_status: String = row.try_get("calculation_status")?;
        let bank_name: Option<String> = row.try_get("bank_name")?;
        let account_confirmed: bool = row.try_get("account_confirmed")?;
        let account_reported: bool = row.try_get("account_reported")?;
        let has_open_exception: bool = row.try_get("has_open_exception")?;
        let net_won: Option<i64> = row.try_get("net_won")?;
        let exclude = |reason| BankTransferExclusion {
            line_id,
            employee_id,
            employee_name: employee_name.clone(),
            reason,
            net_pay_won: net_won,
        };

        if has_open_exception {
            excluded.push(exclude("OPEN_EXCEPTION"));
            continue;
        }
        if calc_status == "BLOCKED_LEGAL_GATE" || net_won.is_none() {
            excluded.push(exclude("BLOCKED_OR_UNCALCULATED"));
            continue;
        }
        if bank_name.is_none() {
            excluded.push(exclude("MISSING_BANK_ACCOUNT"));
            continue;
        }
        if account_reported {
            excluded.push(exclude("REPORTED_BANK_ACCOUNT"));
            continue;
        }
        if confirmation_required && !account_confirmed {
            excluded.push(exclude("UNCONFIRMED_BANK_ACCOUNT"));
            continue;
        }
        let net_pay_won = net_won.unwrap_or(0);
        if net_pay_won <= 0 {
            excluded.push(exclude("NON_POSITIVE_NET_PAY"));
            continue;
        }

        total_transfer += i128::from(net_pay_won);
        items.push(BankTransferItem {
            line_id,
            employee_id,
            employee_number: row.try_get("employee_number")?,
            employee_name,
            department: row.try_get("department")?,
            bank_account_registered: true,
            bank_name,
            account_last4: row.try_get("account_last4")?,
            net_pay_won,
            payment_memo: format!("PAYROLL-{month_tag}"),
            account_version: row.try_get("account_version")?,
        });
    }

    let short_id = &run_id.to_string()[..8];
    Ok(BankTransferBatch {
        run_id,
        attribution_month,
        pay_date: pay_date.map(|d| d.to_string()),
        run_status: status,
        currency: "KRW",
        batch_reference: format!("BT-{month_tag}-{short_id}"),
        transfer_count: items.len(),
        total_transfer_won: i64::try_from(total_transfer).unwrap_or(i64::MAX),
        excluded_count: excluded.len(),
        items,
        excluded,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn batch(items: &[i64], excluded: &[Option<i64>]) -> BankTransferBatch {
        let id = Uuid::nil();
        BankTransferBatch {
            run_id: id,
            attribution_month: None,
            pay_date: None,
            run_status: "DISBURSEMENT_SCHEDULED".into(),
            currency: "KRW",
            batch_reference: "BT".into(),
            transfer_count: items.len(),
            total_transfer_won: items.iter().sum(),
            excluded_count: excluded.len(),
            items: items
                .iter()
                .map(|&net_pay_won| BankTransferItem {
                    line_id: id,
                    employee_id: None,
                    employee_number: None,
                    employee_name: "Kim".into(),
                    department: None,
                    bank_account_registered: true,
                    bank_name: None,
                    account_last4: None,
                    net_pay_won,
                    payment_memo: "PAYROLL".into(),
                    account_version: None,
                })
                .collect(),
            excluded: excluded
                .iter()
                .map(|&net_pay_won| BankTransferExclusion {
                    line_id: id,
                    employee_id: None,
                    employee_name: "Lee".into(),
                    reason: "MISSING_BANK_ACCOUNT",
                    net_pay_won,
                })
                .collect(),
        }
    }

    #[test]
    fn a_file_records_what_it_pays_and_what_it_leaves_unpaid() {
        let paid = batch(&[2_000_000], &[Some(500_000), None, Some(-10_000)]);
        assert_eq!(paid.outstanding_won(), 500_000);
        assert_eq!(
            paid.transfer_record(),
            serde_json::json!([{ "line_id": Uuid::nil(), "net_pay_won": 2_000_000 }])
        );
        assert_ne!(
            paid.transfer_record(),
            batch(&[1_999_999], &[]).transfer_record()
        );
    }

    #[test]
    fn files_compare_on_lines_nets_and_the_account_version_where_both_kept_one() {
        let legacy = serde_json::json!([{ "line_id": Uuid::nil(), "net_pay_won": 100 }]);
        let versioned = |version: &str| serde_json::json!([{ "line_id": Uuid::nil(), "net_pay_won": 100, "account_version": version }]);
        assert!(same_transfer(&legacy, &versioned("v1")));
        assert!(same_transfer(&versioned("v1"), &versioned("v1")));
        assert!(!same_transfer(&versioned("v1"), &versioned("v2")));
        assert!(!same_transfer(
            &legacy,
            &serde_json::json!([{ "line_id": Uuid::nil(), "net_pay_won": 101 }])
        ));
        assert!(!same_transfer(&legacy, &serde_json::json!([])));
        assert!(!same_transfer(&legacy, &serde_json::json!({})));
    }

    #[test]
    fn paid_counts_what_the_submitted_file_left_out_and_refuses_a_changed_net() {
        let line = |n: u128| Uuid::from_u128(n);
        let mut run = batch(&[], &[]);
        run.items = batch(&[2_000], &[]).items;
        run.items[0].line_id = line(1);
        run.excluded = batch(&[], &[Some(500), Some(-1)]).excluded;
        (run.excluded[0].line_id, run.excluded[1].line_id) = (line(2), line(3));
        // The bank paid lines 1 and 2: line 2's account was removed since, and it was paid all the same.
        let paid_both = serde_json::json!([
            { "line_id": line(1), "net_pay_won": 2_000 },
            { "line_id": line(2), "net_pay_won": 500 },
        ]);
        assert_eq!(run.outstanding_after(&paid_both), Some(0));
        let paid_one = serde_json::json!([{ "line_id": line(1), "net_pay_won": 2_000 }]);
        assert_eq!(run.outstanding_after(&paid_one), Some(500));
        let changed = serde_json::json!([{ "line_id": line(1), "net_pay_won": 1_999 }]);
        assert_eq!(run.outstanding_after(&changed), None);
        let gone = serde_json::json!([{ "line_id": line(9), "net_pay_won": 1 }]);
        assert_eq!(run.outstanding_after(&gone), None);
    }
}
