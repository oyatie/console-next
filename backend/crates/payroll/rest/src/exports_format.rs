// SPDX-License-Identifier: LicenseRef-Proprietary
//! Formula-injection-safe CSV and XLSX formatters for wage ledger and generic
//! bank transfer exports (zero floats; exact integer minutes and won; zero GL).

use std::collections::HashMap;

use console_hr_adapter_postgres::bank_account::transfer::OpenedAccount;
use console_payroll_adapter_postgres::exports::{BankTransferBatch, WageLedgerReport};
use console_platform_excel::umya_spreadsheet;
use uuid::Uuid;

/// A plain signed number (a clawback amount, a negative hundredths value)
/// cannot start a formula, so it stays a number the spreadsheet can sum.
fn is_plain_number(raw: &str) -> bool {
    let digits = raw.strip_prefix('-').unwrap_or(raw);
    let (whole, frac) = digits.split_once('.').unwrap_or((digits, "0"));
    !whole.is_empty()
        && !frac.is_empty()
        && whole.bytes().all(|b| b.is_ascii_digit())
        && frac.bytes().all(|b| b.is_ascii_digit())
}

fn csv_cell(raw: &str) -> String {
    let trimmed = raw.trim_start();
    let safe = if !is_plain_number(raw) && trimmed.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{raw}")
    } else {
        raw.to_owned()
    };
    if safe.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

fn encode_csv(rows: &[Vec<String>]) -> Vec<u8> {
    let mut out = String::from("\u{FEFF}");
    for row in rows {
        for (idx, cell) in row.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            out.push_str(&csv_cell(cell));
        }
        out.push_str("\r\n");
    }
    out.into_bytes()
}

/// Exact days from millionths of a day, with no trailing zeros (0.125, 21).
fn fmt_micro_days(v: Option<i64>) -> String {
    let Some(n) = v else {
        return String::new();
    };
    let sign = if n < 0 { "-" } else { "" };
    let abs = n.unsigned_abs();
    let frac = format!("{:06}", abs % 1_000_000);
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() {
        format!("{sign}{}", abs / 1_000_000)
    } else {
        format!("{sign}{}.{frac}", abs / 1_000_000)
    }
}

fn fmt_minutes_as_hhmm(v: Option<i64>) -> String {
    let Some(m) = v else {
        return String::new();
    };
    let sign = if m < 0 { "-" } else { "" };
    let abs = m.unsigned_abs();
    format!("{sign}{}:{:02}", abs / 60, abs % 60)
}

fn fmt_opt_i64(v: Option<i64>) -> String {
    v.map(|n| n.to_string()).unwrap_or_default()
}

fn wage_ledger_table(report: &WageLedgerReport) -> Vec<Vec<String>> {
    let mut rows = vec![vec![
        "Employee No".into(),
        "Name".into(),
        "Birth Date".into(),
        "Hire Date".into(),
        "Department".into(),
        "Position".into(),
        "Work Days".into(),
        "Regular Hours".into(),
        "Overtime Hours".into(),
        "Night Hours".into(),
        "Holiday Hours".into(),
        "Base Pay (KRW)".into(),
        "Overtime Pay (KRW)".into(),
        "Meal Allowance (KRW)".into(),
        "Retro Adjustment (KRW)".into(),
        "Other Allowance (KRW)".into(),
        "Taxable (KRW)".into(),
        "Gross Pay (KRW)".into(),
        "National Pension (KRW)".into(),
        "Health Insurance (KRW)".into(),
        "Long-Term Care (KRW)".into(),
        "Employment Insurance (KRW)".into(),
        "Income Tax (KRW)".into(),
        "Local Income Tax (KRW)".into(),
        "Provisional Settlement (KRW)".into(),
        "Other Deductions (KRW)".into(),
        "Total Deductions (KRW)".into(),
        "Net Pay (KRW)".into(),
        "Provisional Rates".into(),
        "Calculation Basis".into(),
    ]];
    for row in &report.rows {
        // A line never calculated has no deductions to itemize: blank, not 0.
        let item = |won: i64| {
            row.total_deductions_won
                .map_or_else(String::new, |_| won.to_string())
        };
        rows.push(vec![
            row.employee_number.clone().unwrap_or_default(),
            row.employee_name.clone(),
            row.birth_date_or_masked_id.clone().unwrap_or_default(),
            row.hire_date.clone().unwrap_or_else(|| "MISSING".into()),
            row.department.clone().unwrap_or_default(),
            row.position.clone().unwrap_or_default(),
            fmt_micro_days(row.work_days_micro),
            fmt_minutes_as_hhmm(row.regular_minutes),
            fmt_minutes_as_hhmm(row.overtime_minutes),
            fmt_minutes_as_hhmm(row.night_minutes),
            fmt_minutes_as_hhmm(row.holiday_minutes),
            fmt_opt_i64(row.base_pay_won),
            fmt_opt_i64(row.overtime_pay_won),
            fmt_opt_i64(row.meal_allowance_won),
            fmt_opt_i64(row.retro_adjustment_won),
            fmt_opt_i64(row.other_allowance_won),
            fmt_opt_i64(row.taxable_won),
            fmt_opt_i64(row.gross_won),
            item(row.deductions.national_pension_won),
            item(row.deductions.health_insurance_won),
            item(row.deductions.long_term_care_won),
            item(row.deductions.employment_insurance_won),
            item(row.deductions.income_tax_won),
            item(row.deductions.local_income_tax_won),
            item(row.deductions.provisional_settlement_won),
            item(row.deductions.other_deductions_won),
            fmt_opt_i64(row.total_deductions_won),
            fmt_opt_i64(row.net_won),
            row.provisional_rate_codes.join(" "),
            row.calculation_basis.clone(),
        ]);
    }
    rows
}

pub(crate) fn wage_ledger_csv(report: &WageLedgerReport) -> Vec<u8> {
    encode_csv(&wage_ledger_table(report))
}

pub(crate) fn wage_ledger_xlsx(report: &WageLedgerReport) -> Result<Vec<u8>, String> {
    let mut book = umya_spreadsheet::new_file();
    let sheet = book
        .sheet_mut(0)
        .map_err(|_| "workbook has no worksheet".to_owned())?;
    sheet.set_name("WageLedger");
    let title = format!(
        "Wage Ledger ({}) - {}",
        report
            .attribution_month
            .as_deref()
            .unwrap_or(&report.period_end),
        report.statutory_basis
    );
    sheet.cell_mut((1u32, 1u32)).set_value_string(title);
    let table = wage_ledger_table(report);
    // The won columns are numbers a spreadsheet can total; every other cell stays text.
    let money: Vec<bool> = table[0].iter().map(|h| h.ends_with(" (KRW)")).collect();
    for (row_idx, cols) in table.iter().enumerate() {
        let y = u32::try_from(row_idx + 2).map_err(|_| "row limit exceeded".to_owned())?;
        for (col_idx, value) in cols.iter().enumerate() {
            let x = u32::try_from(col_idx + 1).map_err(|_| "column limit exceeded".to_owned())?;
            let cell = sheet.cell_mut((x, y));
            if row_idx > 0 && money.get(col_idx) == Some(&true) {
                won_cell(cell, value)?;
            } else {
                cell.set_value_string(value);
            }
        }
    }
    let mut bytes = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut bytes)
        .map_err(|err| format!("failed to write xlsx: {err}"))?;
    Ok(bytes)
}

/// The generic bulk-transfer layout: one transfer per row, the receiving bank's code, account and
/// holder, the amount and the recipient's statement memo, then the people it pays for reconciling.
fn bank_transfer_table(
    batch: &BankTransferBatch,
    accounts: &HashMap<Uuid, OpenedAccount>,
) -> Vec<Vec<String>> {
    let mut rows = vec![
        [
            "Bank Code",
            "Account Number",
            "Account Holder",
            "Amount (KRW)",
            "Recipient Memo",
            "Employee No",
            "Employee Name",
            "Batch Ref",
        ]
        .map(String::from)
        .to_vec(),
    ];
    for item in &batch.items {
        let Some(account) = item.employee_id.and_then(|id| accounts.get(&id)) else {
            continue;
        };
        rows.push(vec![
            account.bank_code.clone(),
            account.number.digits().to_owned(),
            account.holder_name.clone(),
            item.net_pay_won.to_string(),
            item.payment_memo.clone(),
            item.employee_number.clone().unwrap_or_default(),
            item.employee_name.clone(),
            batch.batch_reference.clone(),
        ]);
    }
    rows
}

/// For direct upload to the bank: a spreadsheet that opens it reads the bank code and the
/// account number as numbers, dropping leading zeros and the precision of long numbers.
pub(crate) fn bank_transfer_csv(
    batch: &BankTransferBatch,
    accounts: &HashMap<Uuid, OpenedAccount>,
) -> Vec<u8> {
    encode_csv(&bank_transfer_table(batch, accounts))
}

/// The same file as a workbook: every cell text, so bank code 004 and a 16-digit number keep
/// every digit, except the amount, an integer number of won.
pub(crate) fn bank_transfer_xlsx(
    batch: &BankTransferBatch,
    accounts: &HashMap<Uuid, OpenedAccount>,
) -> Result<Vec<u8>, String> {
    const AMOUNT: usize = 3;
    let mut book = umya_spreadsheet::new_file();
    let sheet = book
        .sheet_mut(0)
        .map_err(|_| "workbook has no worksheet".to_owned())?;
    sheet.set_name("BankTransfer");
    for (row_idx, cols) in bank_transfer_table(batch, accounts).iter().enumerate() {
        let y = u32::try_from(row_idx + 1).map_err(|_| "row limit exceeded".to_owned())?;
        for (col_idx, value) in cols.iter().enumerate() {
            let x = u32::try_from(col_idx + 1).map_err(|_| "column limit exceeded".to_owned())?;
            let cell = sheet.cell_mut((x, y));
            if row_idx > 0 && col_idx == AMOUNT {
                won_cell(cell, value)?;
            } else {
                cell.set_value_string(value);
            }
        }
    }
    let mut bytes = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut bytes)
        .map_err(|err| format!("failed to write xlsx: {err}"))?;
    Ok(bytes)
}

/// A whole number of won as an exact number cell; a blank or anything else as text.
fn won_cell(cell: &mut umya_spreadsheet::Cell, value: &str) -> Result<(), String> {
    // f64 holds every integer below 2^53 exactly; a won amount past it is refused, not rounded.
    const EXACT: u64 = 1 << 53;
    match value.parse::<i64>() {
        Ok(won) if won.unsigned_abs() < EXACT => {
            #[allow(clippy::cast_precision_loss)] // exact: |won| < 2^53, checked above
            cell.set_value_number(won as f64);
        }
        Ok(_) => return Err("an amount is too large for a spreadsheet cell".to_owned()),
        Err(_) => {
            cell.set_value_string(value);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "exports_format_xlsx_tests.rs"]
mod xlsx_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_exact_days_and_minutes_without_floats_and_neutralizes_formulas() {
        assert_eq!(fmt_micro_days(Some(21_000_000)), "21");
        assert_eq!(fmt_micro_days(Some(20_500_000)), "20.5");
        // A 0.125-day balance stays 0.125, never 0.13.
        assert_eq!(fmt_micro_days(Some(125_000)), "0.125");
        assert_eq!(fmt_minutes_as_hhmm(Some(930)), "15:30");
        assert_eq!(csv_cell("=SUM(A1:A2)"), "'=SUM(A1:A2)");
        assert_eq!(csv_cell("hello,world"), "\"hello,world\"");
    }

    #[test]
    fn negative_amounts_stay_numbers_while_dash_led_text_is_neutralized() {
        assert_eq!(csv_cell("-80000"), "-80000");
        assert_eq!(csv_cell("-20.50"), "-20.50");
        assert_eq!(csv_cell("-2+3"), "'-2+3");
        assert_eq!(csv_cell("-cmd|' /C calc'!A0"), "'-cmd|' /C calc'!A0");
        assert_eq!(csv_cell("-"), "'-");
    }

    #[test]
    fn a_line_never_calculated_leaves_its_deduction_items_blank() {
        use console_payroll_adapter_postgres::exports::{LedgerDeductions, WageLedgerRow};
        let row = |total: Option<i64>| WageLedgerRow {
            line_id: uuid::Uuid::nil(),
            employee_id: None,
            employee_number: None,
            employee_name: "Synthetic".into(),
            birth_date_or_masked_id: None,
            hire_date: None,
            department: None,
            position: None,
            work_days_hundredths: None,
            work_days_micro: None,
            regular_minutes: None,
            overtime_minutes: None,
            night_minutes: None,
            holiday_minutes: None,
            base_pay_won: None,
            overtime_pay_won: None,
            meal_allowance_won: None,
            retro_adjustment_won: None,
            other_allowance_won: None,
            taxable_won: None,
            gross_won: total.map(|_| 3_000_000),
            deductions: LedgerDeductions::default(),
            total_deductions_won: total,
            net_won: total.map(|t| 3_000_000 - t),
            calculation_status: "UNCALCULATED".into(),
            calculation_basis: String::new(),
            wage_source_kind: None,
            tax_table_version: None,
            provisional: false,
            provisional_rate_codes: Vec::new(),
        };
        let report = |total| WageLedgerReport {
            run_id: uuid::Uuid::nil(),
            attribution_month: None,
            period_start: "2026-11-01".into(),
            period_end: "2026-11-30".into(),
            pay_date: None,
            run_status: "APPROVED".into(),
            statutory_basis: String::new(),
            employee_count: 1,
            total_gross_won: 0,
            total_deductions_won: 0,
            total_net_won: 0,
            rows: vec![row(total)],
        };
        let table = wage_ledger_table(&report(None));
        let first = table[0]
            .iter()
            .position(|h| h == "National Pension (KRW)")
            .unwrap();
        let last = table[0]
            .iter()
            .position(|h| h == "Other Deductions (KRW)")
            .unwrap();
        assert!(
            table[1][first..=last].iter().all(String::is_empty),
            "{:?}",
            &table[1][first..=last]
        );
        let table = wage_ledger_table(&report(Some(0)));
        assert!(table[1][first..=last].iter().all(|cell| cell == "0"));
        // A statutory field the roster lacks is marked, never left looking like a value.
        let hire = table[0].iter().position(|h| h == "Hire Date").unwrap();
        assert_eq!(table[1][hire], "MISSING");
    }
}
