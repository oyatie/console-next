// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_payroll_adapter_postgres::contract_source::{
    ActiveContractTerms, annual_remainder_won, apply_contract_terms_to_canonical_rows,
    monthly_base_from_contract,
};
use console_payroll_adapter_postgres::exports::{compute_other_allowance_won, mask_birth_date};
use serde_json::{Value, json};
use uuid::Uuid;

fn tax_row() -> Value {
    json!({
        "table_version": "2026-01",
        "monthly_income_tax_won": 90_000,
        "local_income_tax_won": 9_000
    })
}

fn contract_terms(base: i64, covers_full_period: bool) -> ActiveContractTerms {
    ActiveContractTerms {
        contract_id: Uuid::nil(),
        pay_unit: "MONTHLY".into(),
        wage_won: base,
        weekly_minutes: Some(2400),
        monthly_base_won: Some(base),
        covers_full_period,
    }
}

#[test]
fn birth_date_is_masked_by_default_for_wage_ledger_exports() {
    assert_eq!(mask_birth_date(None), None);
    assert_eq!(mask_birth_date(Some("   ".into())), None);
    assert_eq!(
        mask_birth_date(Some("1990-05-14".into())).as_deref(),
        Some("1990-**-**")
    );
    assert_eq!(
        mask_birth_date(Some("900514-1234567".into())).as_deref(),
        Some("900514-*******")
    );
}

#[test]
fn other_allowance_handles_none_breakdown_exact_identity_and_fail_closed_overflow() {
    assert_eq!(
        compute_other_allowance_won(Some(3_000_000), None, None, None, Some(200_000)).unwrap(),
        None
    );
    assert_eq!(
        compute_other_allowance_won(
            Some(3_800_000),
            Some(3_000_000),
            Some(300_000),
            Some(200_000),
            Some(300_000),
        )
        .unwrap(),
        Some(0)
    );
    assert_eq!(
        compute_other_allowance_won(
            Some(3_950_000),
            Some(3_000_000),
            Some(300_000),
            Some(200_000),
            Some(300_000),
        )
        .unwrap(),
        Some(150_000)
    );
    let err = compute_other_allowance_won(
        Some(3_800_000),
        Some(3_150_000),
        Some(350_000),
        Some(200_000),
        Some(300_000),
    )
    .unwrap_err();
    assert_eq!(
        err.to_string(),
        "wage ledger itemized components exceed gross pay"
    );
}

#[test]
fn monthly_and_annual_contracts_convert_without_floats() {
    assert_eq!(
        monthly_base_from_contract("MONTHLY", 3_500_000),
        Some(3_500_000)
    );
    assert_eq!(
        monthly_base_from_contract("ANNUAL", 48_000_000),
        Some(4_000_000)
    );
    // 40,000,000 / 12 = 3,333,333.33…: ⌊A / 12⌋ a month, and the 4 won left over once a
    // contract year, in the period holding its last day, so the year pays exactly A.
    assert_eq!(
        monthly_base_from_contract("ANNUAL", 40_000_000),
        Some(3_333_333)
    );
    let start = time::macros::date!(2026 - 03 - 15);
    let month = |m: u8| {
        let first =
            time::Date::from_calendar_date(2027, time::Month::try_from(m).unwrap(), 1).unwrap();
        let next = time::Date::from_calendar_date(
            if m == 12 { 2028 } else { 2027 },
            time::Month::try_from(m % 12 + 1).unwrap(),
            1,
        )
        .unwrap();
        annual_remainder_won(40_000_000, start, first, next.previous_day().unwrap())
    };
    assert_eq!(
        (1..=12).map(month).collect::<Vec<_>>(),
        [0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    let year: i64 = (0..12).map(|_| 3_333_333).sum::<i64>() + 4;
    assert_eq!(year, 40_000_000);
    let leap = time::macros::date!(2028 - 02 - 29);
    let feb = (
        time::macros::date!(2029 - 02 - 01),
        time::macros::date!(2029 - 02 - 28),
    );
    assert_eq!(annual_remainder_won(40_000_000, leap, feb.0, feb.1), 4);
    assert_eq!(monthly_base_from_contract("HOURLY", 15_000), None);
}

#[test]
fn contract_fallback_preserves_tax_gate_import_precedence_and_proration_guards() {
    let full = contract_terms(3_200_000, true);
    let partial = contract_terms(3_200_000, false);

    let with_tax = vec![json!({
        "payroll": {
            "meal_allowance_won": 200_000,
            "nts_tax_row": tax_row()
        }
    })];
    let (filled, used) = apply_contract_terms_to_canonical_rows(with_tax, Some(&full)).unwrap();
    assert!(used);
    assert_eq!(filled[0]["payroll"]["base_pay_won"], 3_200_000);
    assert_eq!(filled[0]["payroll"]["monthly_gross_pay_won"], 3_400_000);

    let import_first = vec![json!({
        "payroll": {
            "base_pay_won": 3_000_000,
            "overtime_pay_won": 250_000,
            "meal_allowance_won": 200_000,
            "nts_tax_row": tax_row()
        }
    })];
    let (kept, used_import) =
        apply_contract_terms_to_canonical_rows(import_first, Some(&full)).unwrap();
    assert!(!used_import);
    assert_eq!(kept[0]["payroll"]["base_pay_won"], 3_000_000);
    assert_eq!(kept[0]["payroll"]["monthly_gross_pay_won"], 3_450_000);

    let needs_proration = vec![json!({
        "payroll": { "meal_allowance_won": 200_000, "nts_tax_row": tax_row() }
    })];
    assert_eq!(
        apply_contract_terms_to_canonical_rows(needs_proration, Some(&partial)).unwrap_err(),
        "CONTRACT_TERMS_REQUIRES_PRORATION"
    );
}
