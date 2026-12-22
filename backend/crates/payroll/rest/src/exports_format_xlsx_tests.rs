// SPDX-License-Identifier: LicenseRef-Proprietary
use std::collections::HashMap;
use std::io::Cursor;

use console_hr_adapter_postgres::bank_account::transfer::OpenedAccount;
use console_hr_domain::personal::bank_account::AccountNumber;
use console_payroll_adapter_postgres::exports::{BankTransferBatch, BankTransferItem};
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
