// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The statutory ledger's deduction columns must add up to the line's total.

use console_payroll_adapter_postgres::exports::itemize_ledger_deductions;
use serde_json::json;

fn line(code: &str, amount_won: i64) -> serde_json::Value {
    json!({ "code": code, "label_ko": code, "amount_won": amount_won, "source_url": "" })
}

fn statutory() -> Vec<serde_json::Value> {
    vec![
        line("NATIONAL_PENSION", 135_000),
        line("HEALTH_INSURANCE", 106_350),
        line("LONG_TERM_CARE", 13_770),
        line("EMPLOYMENT_INSURANCE", 27_000),
        line("INCOME_TAX", 65_210),
        line("LOCAL_INCOME_TAX", 6_520),
    ]
}

#[test]
fn a_recovery_settlement_gets_its_own_column_and_the_columns_reconcile() {
    let mut items = statutory();
    items.push(line("PROVISIONAL_SETTLEMENT", 2_950));
    let total = 353_850 + 2_950;
    let d = itemize_ledger_deductions(Some(&json!(items)), Some(total)).unwrap();
    assert_eq!(d.national_pension_won, 135_000);
    assert_eq!(d.local_income_tax_won, 6_520);
    assert_eq!(d.provisional_settlement_won, 2_950);
    assert_eq!(d.other_deductions_won, 0);
    let columns = d.national_pension_won
        + d.health_insurance_won
        + d.long_term_care_won
        + d.employment_insurance_won
        + d.income_tax_won
        + d.local_income_tax_won
        + d.provisional_settlement_won
        + d.other_deductions_won;
    assert_eq!(columns, total);
}

#[test]
fn a_refund_settlement_is_a_negative_column_and_still_reconciles() {
    let mut items = statutory();
    items.push(line("PROVISIONAL_SETTLEMENT", -4_000));
    let d = itemize_ledger_deductions(Some(&json!(items)), Some(353_850 - 4_000)).unwrap();
    assert_eq!(d.provisional_settlement_won, -4_000);
}

#[test]
fn an_unknown_code_or_an_unitemized_remainder_shows_as_other() {
    let mut items = statutory();
    items.push(line("UNION_DUES", 10_000));
    let d = itemize_ledger_deductions(Some(&json!(items)), Some(363_850)).unwrap();
    assert_eq!(d.other_deductions_won, 10_000);
    // A stored total that its lines do not explain is shown, never dropped.
    let d = itemize_ledger_deductions(Some(&json!([])), Some(373_300)).unwrap();
    assert_eq!(d.other_deductions_won, 373_300);
    let d = itemize_ledger_deductions(Some(&json!(statutory())), Some(353_849)).unwrap();
    assert_eq!(d.other_deductions_won, -1);
}

#[test]
fn an_uncalculated_line_has_no_amounts_to_reconcile() {
    let d = itemize_ledger_deductions(None, None).unwrap();
    assert_eq!(d.national_pension_won, 0);
    assert_eq!(d.provisional_settlement_won, 0);
    assert_eq!(d.other_deductions_won, 0);
}
