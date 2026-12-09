// SPDX-License-Identifier: LicenseRef-Proprietary
//! Formula-injection-safe CSV and XLSX formatters for payroll exports
//! (zero floats; exact integer minutes and won).

use console_payroll_adapter_postgres::exports::{
    BankTransferBatch, PayrollGlJournalReport, WageLedgerReport,
};
use console_platform_excel::umya_spreadsheet;

fn csv_cell(raw: &str) -> String {
    let trimmed = raw.trim_start();
    let safe = if trimmed.starts_with(['=', '+', '-', '@', '\t', '\r']) {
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

fn fmt_hundredths(v: Option<i64>) -> String {
    let Some(n) = v else {
        return String::new();
    };
    let sign = if n < 0 { "-" } else { "" };
    let abs = n.unsigned_abs();
    let frac = abs % 100;
    if frac == 0 {
        format!("{sign}{}", abs / 100)
    } else {
        format!("{sign}{}.{:02}", abs / 100, frac)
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
        "Total Deductions (KRW)".into(),
        "Net Pay (KRW)".into(),
        "Calculation Basis".into(),
    ]];
    for row in &report.rows {
        rows.push(vec![
            row.employee_number.clone().unwrap_or_default(),
            row.employee_name.clone(),
            row.birth_date_or_masked_id.clone().unwrap_or_default(),
            row.hire_date.clone().unwrap_or_default(),
            row.department.clone().unwrap_or_default(),
            row.position.clone().unwrap_or_default(),
            fmt_hundredths(row.work_days_hundredths),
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
            row.national_pension_won.to_string(),
            row.health_insurance_won.to_string(),
            row.long_term_care_won.to_string(),
            row.employment_insurance_won.to_string(),
            row.income_tax_won.to_string(),
            row.local_income_tax_won.to_string(),
            fmt_opt_i64(row.total_deductions_won),
            fmt_opt_i64(row.net_won),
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
    for (row_idx, cols) in wage_ledger_table(report).iter().enumerate() {
        let y = u32::try_from(row_idx + 2).map_err(|_| "row limit exceeded".to_owned())?;
        for (col_idx, value) in cols.iter().enumerate() {
            let x = u32::try_from(col_idx + 1).map_err(|_| "column limit exceeded".to_owned())?;
            sheet.cell_mut((x, y)).set_value_string(value);
        }
    }
    let mut bytes = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut bytes)
        .map_err(|err| format!("failed to write xlsx: {err}"))?;
    Ok(bytes)
}

pub(crate) fn bank_transfer_csv(batch: &BankTransferBatch) -> Vec<u8> {
    let mut rows = vec![vec![
        "Batch Ref".into(),
        "Employee No".into(),
        "Employee Name".into(),
        "Department".into(),
        "Deposit Account Registered".into(),
        "Currency".into(),
        "Net Pay (KRW)".into(),
        "Payment Memo".into(),
    ]];
    for item in &batch.items {
        rows.push(vec![
            batch.batch_reference.clone(),
            item.employee_number.clone().unwrap_or_default(),
            item.employee_name.clone(),
            item.department.clone().unwrap_or_default(),
            if item.bank_account_registered {
                "REGISTERED".into()
            } else {
                "MISSING".into()
            },
            batch.currency.to_owned(),
            item.net_pay_won.to_string(),
            item.payment_memo.clone(),
        ]);
    }
    encode_csv(&rows)
}

pub(crate) fn gl_journal_csv(journal: &PayrollGlJournalReport) -> Vec<u8> {
    let mut rows = vec![vec![
        "Line No".into(),
        "Account Code".into(),
        "Account Name (KO)".into(),
        "Account Name (EN)".into(),
        "Cost Center".into(),
        "Debit (KRW)".into(),
        "Credit (KRW)".into(),
        "Description".into(),
    ]];
    for entry in &journal.entries {
        rows.push(vec![
            entry.line_no.to_string(),
            entry.account_code.clone(),
            entry.account_name_ko.clone(),
            entry.account_name_en.clone(),
            entry.cost_center.clone(),
            entry.debit_won.to_string(),
            entry.credit_won.to_string(),
            entry.description.clone(),
        ]);
    }
    rows.push(vec![
        "TOTAL".into(),
        String::new(),
        String::new(),
        "Total".into(),
        String::new(),
        journal.total_debit_won.to_string(),
        journal.total_credit_won.to_string(),
        if journal.balanced {
            "BALANCED".into()
        } else {
            "UNBALANCED".into()
        },
    ]);
    encode_csv(&rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_hundredths_and_minutes_without_floats_and_neutralizes_formulas() {
        assert_eq!(fmt_hundredths(Some(2100)), "21");
        assert_eq!(fmt_hundredths(Some(2050)), "20.50");
        assert_eq!(fmt_minutes_as_hhmm(Some(930)), "15:30");
        assert_eq!(csv_cell("=SUM(A1:A2)"), "'=SUM(A1:A2)");
        assert_eq!(csv_cell("hello,world"), "\"hello,world\"");
    }
}
