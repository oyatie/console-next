// SPDX-License-Identifier: LicenseRef-Proprietary
use std::collections::HashMap;
use std::io::Cursor;

use console_hr_adapter_postgres::bank_account::transfer::OpenedAccount;
use console_hr_domain::personal::bank_account::AccountNumber;
use console_payroll_adapter_postgres::exports::{
    BankTransferBatch, BankTransferItem, LedgerDeductions, WageLedgerReport, WageLedgerRow,
};
use console_platform_excel::umya_spreadsheet;
use uuid::Uuid;

/// A spreadsheet that opens the file keeps bank code 004 and every digit of a 16-digit number,
/// and the amount stays an exact integer.
#[test]
fn the_workbook_keeps_bank_codes_and_long_numbers_as_text() {
    let employee = Uuid::from_u128(7);
    let batch = BankTransferBatch {
        run_id: Uuid::nil(),
        attribution_month: Some("2026-11".into()),
        pay_date: None,
        run_status: "APPROVED".into(),
        currency: "KRW",
        batch_reference: "BT-2026-11-00000000".into(),
        transfer_count: 1,
        total_transfer_won: 2_345_678,
        excluded_count: 0,
        items: vec![BankTransferItem {
            line_id: Uuid::nil(),
            employee_id: Some(employee),
            employee_number: Some("0042".into()),
            employee_name: "Kim Synthetic".into(),
            department: None,
            bank_account_registered: true,
            bank_name: Some("Synthetic Bank".into()),
            account_last4: Some("3456".into()),
            bank_code: None,
            doubt: None,
            net_pay_won: 2_345_678,
            payment_memo: "PAYROLL-2026-11".into(),
            account_version: None,
        }],
        excluded: Vec::new(),
    };
    let opened = HashMap::from([(
        employee,
        OpenedAccount {
            employee_id: employee,
            bank_code: "004".into(),
            bank_name: "Synthetic Bank".into(),
            holder_name: "Kim Synthetic".into(),
            number: AccountNumber::from_opened("0012345678903456").unwrap(),
        },
    )]);
    let bytes = super::bank_transfer_xlsx(&batch, &opened).unwrap();
    let book = umya_spreadsheet::reader::xlsx::read_reader(Cursor::new(bytes), true).unwrap();
    let sheet = book.sheet(0).unwrap();
    let cell = |x: u32, y: u32| {
        sheet
            .cell((x, y))
            .map(|c| c.value().to_string())
            .unwrap_or_default()
    };
    assert_eq!(cell(1, 2), "004");
    assert_eq!(cell(2, 2), "0012345678903456");
    assert_eq!(cell(4, 2), "2345678");
    assert_eq!(cell(6, 2), "0042");
}

fn ledger_row(total: Option<i64>) -> WageLedgerRow {
    WageLedgerRow {
        line_id: Uuid::nil(),
        employee_id: None,
        employee_number: Some("00123".into()),
        employee_name: "=1+2".into(),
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
    }
}

/// The wage ledger's money columns are numbers a spreadsheet can total, exact to the won; every other cell stays
/// text, so an employee number keeps its leading zeros and text that looks like a formula is never one.
#[test]
fn the_wage_ledger_writes_money_as_exact_numbers_and_everything_else_as_text() {
    let mut ledger = WageLedgerReport {
        run_id: Uuid::nil(),
        attribution_month: Some("2026-11".into()),
        period_start: "2026-11-01".into(),
        period_end: "2026-11-30".into(),
        pay_date: None,
        run_status: "APPROVED".into(),
        statutory_basis: String::new(),
        employee_count: 2,
        total_gross_won: 0,
        total_deductions_won: 0,
        total_net_won: 0,
        rows: vec![ledger_row(Some(-7_500)), ledger_row(None)],
    };
    let bytes = super::wage_ledger_xlsx(&ledger).unwrap();
    let book = umya_spreadsheet::reader::xlsx::read_reader(Cursor::new(bytes), true).unwrap();
    let sheet = book.sheet(0).unwrap();
    let number = |at: &str| sheet.cell(at).and_then(|c| c.value_number());
    assert_eq!(sheet.cell("A3").unwrap().value(), "00123");
    assert_eq!(sheet.cell("B3").unwrap().value(), "=1+2");
    assert!(!sheet.cell("B3").unwrap().is_formula());
    // Gross pay, a zero deduction item, a negative total and the net pay.
    assert_eq!(number("R3"), Some(3_000_000.0));
    assert_eq!(number("S3"), Some(0.0));
    assert_eq!(number("AA3"), Some(-7_500.0));
    assert_eq!(number("AB3"), Some(3_007_500.0));
    // A line never calculated stays blank, not 0.
    assert!(sheet.cell("AA4").is_none_or(|c| c.value().is_empty()));
    // Every integer below 2^53 is exact in a cell; past it the workbook is refused, never rounded.
    ledger.rows[0].gross_won = Some((1 << 53) - 1);
    assert!(super::wage_ledger_xlsx(&ledger).is_ok());
    ledger.rows[0].gross_won = Some(-(1 << 53));
    assert!(super::wage_ledger_xlsx(&ledger).is_err());
}
