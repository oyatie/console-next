// SPDX-License-Identifier: LicenseRef-Proprietary
//! Authoritative HR `employee_contracts` terms reader for payroll calculation.
//!
//! When `payroll_wage_sources` has no explicit override for a run line, active
//! non-superseded HR contract terms supply authoritative base pay and
//! contractual weekly minutes without ever fabricating missing statutory tax
//! rows.

use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use time::Date;
use uuid::Uuid;

use crate::lifecycle::LifecycleError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveContractTerms {
    pub contract_id: Uuid,
    pub pay_unit: String,
    pub wage_won: i64,
    pub weekly_minutes: Option<i32>,
    pub monthly_base_won: Option<i64>,
    pub covers_full_period: bool,
}

pub type ContractTermsFallback = ActiveContractTerms;

/// Converts exact contractual pay terms into integer monthly won when
/// unambiguous (`MONTHLY` directly, `ANNUAL` only when divisible by 12).
#[must_use]
pub fn monthly_base_from_contract(pay_unit: &str, wage_won: i64) -> Option<i64> {
    if wage_won <= 0 {
        return None;
    }
    match pay_unit {
        "MONTHLY" => Some(wage_won),
        "ANNUAL" if wage_won % 12 == 0 => Some(wage_won / 12),
        _ => None,
    }
}

/// Loads the active non-superseded HR contract in force for `employee_id` over
/// `[period_start, period_end]`. `covers_full_period` is `true` iff exactly one
/// active non-superseded contract overlaps the period and spans the entire
/// `[period_start, period_end]` window.
pub async fn active_contract_terms_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    employee_id: Uuid,
    period_start: Date,
    period_end: Date,
) -> Result<Option<ActiveContractTerms>, LifecycleError> {
    let rows = sqlx::query(
        r#"
        SELECT c.id, c.pay_unit, c.wage_won, c.weekly_minutes, c.start_date, c.end_date
        FROM employee_contracts c
        WHERE c.employee_id = $1
          AND c.start_date <= $3
          AND (c.end_date IS NULL OR c.end_date >= $2)
          AND NOT EXISTS (
              SELECT 1
              FROM employee_contracts s
              WHERE s.org_id = c.org_id
                AND s.employee_id = c.employee_id
                AND s.supersedes_id = c.id
          )
        ORDER BY c.start_date DESC, c.created_at DESC
        LIMIT 2
        "#,
    )
    .bind(employee_id)
    .bind(period_start)
    .bind(period_end)
    .fetch_all(tx.as_mut())
    .await?;

    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let start_date: Date = row.try_get("start_date")?;
    let end_date: Option<Date> = row.try_get("end_date")?;
    let covers_full_period = rows.len() == 1
        && start_date <= period_start
        && end_date.is_none_or(|end| end >= period_end);
    let pay_unit: String = row.try_get("pay_unit")?;
    let wage_won: i64 = row.try_get("wage_won")?;
    let monthly_base_won = monthly_base_from_contract(&pay_unit, wage_won);
    Ok(Some(ActiveContractTerms {
        contract_id: row.try_get("id")?,
        pay_unit,
        wage_won,
        weekly_minutes: row.try_get("weekly_minutes")?,
        monthly_base_won,
        covers_full_period,
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OptionalWon {
    Absent,
    Valid(i64),
    Malformed,
}

fn parse_optional_won(obj: &serde_json::Map<String, Value>, key: &str) -> OptionalWon {
    match obj.get(key) {
        None | Some(Value::Null) => OptionalWon::Absent,
        Some(value) => match value.as_i64() {
            Some(amount) if amount >= 0 => OptionalWon::Valid(amount),
            _ => OptionalWon::Malformed,
        },
    }
}

/// Enriches canonical import rows with import-base-first precedence and strict
/// contract fallback validation. Never overwrites malformed import figures and
/// never fabricates an NTS tax row.
pub fn apply_contract_terms_to_canonical_rows(
    rows: Vec<Value>,
    contract: Option<&ActiveContractTerms>,
) -> Result<(Vec<Value>, bool), &'static str> {
    let mut used_contract = false;
    let mut updated = Vec::with_capacity(rows.len());
    for mut row in rows {
        if let Some(payroll) = row.get_mut("payroll").and_then(Value::as_object_mut)
            && payroll.get("nts_tax_row").is_some_and(Value::is_object)
        {
            let gross_field = parse_optional_won(payroll, "monthly_gross_pay_won");
            let base_field = parse_optional_won(payroll, "base_pay_won");
            let overtime_field = parse_optional_won(payroll, "overtime_pay_won");
            let meal_field = parse_optional_won(payroll, "meal_allowance_won");
            let taxable_field = parse_optional_won(payroll, "taxable_won");

            if [
                gross_field,
                base_field,
                overtime_field,
                meal_field,
                taxable_field,
            ]
            .contains(&OptionalWon::Malformed)
            {
                return Err("SOURCE_AMOUNTS_INVALID");
            }

            let overtime = match overtime_field {
                OptionalWon::Valid(v) => v,
                OptionalWon::Absent | OptionalWon::Malformed => 0,
            };
            let meal = match meal_field {
                OptionalWon::Valid(v) => v,
                OptionalWon::Absent | OptionalWon::Malformed => 0,
            };
            let explicit_taxable = match taxable_field {
                OptionalWon::Valid(v) => Some(v),
                OptionalWon::Absent | OptionalWon::Malformed => None,
            };

            match (gross_field, base_field) {
                (OptionalWon::Valid(_), OptionalWon::Valid(_)) => {}
                (OptionalWon::Absent, OptionalWon::Valid(imported_base)) => {
                    let derived_gross = imported_base
                        .checked_add(overtime)
                        .and_then(|v| v.checked_add(meal))
                        .ok_or("SOURCE_AMOUNTS_INVALID")?;
                    if explicit_taxable.is_some_and(|taxable| taxable > derived_gross) {
                        return Err("CONTRACT_FALLBACK_GROSS_IRRECONCILABLE");
                    }
                    payroll.insert(
                        "monthly_gross_pay_won".to_owned(),
                        Value::from(derived_gross),
                    );
                }
                (OptionalWon::Absent, OptionalWon::Absent) => {
                    if let Some(terms) = contract
                        && let Some(contract_base) = terms.monthly_base_won
                    {
                        if !terms.covers_full_period {
                            return Err("CONTRACT_TERMS_REQUIRES_PRORATION");
                        }
                        let derived_gross = contract_base
                            .checked_add(overtime)
                            .and_then(|v| v.checked_add(meal))
                            .ok_or("SOURCE_AMOUNTS_INVALID")?;
                        if explicit_taxable.is_some_and(|taxable| taxable > derived_gross) {
                            return Err("CONTRACT_FALLBACK_GROSS_IRRECONCILABLE");
                        }
                        payroll.insert("base_pay_won".to_owned(), Value::from(contract_base));
                        payroll.insert(
                            "monthly_gross_pay_won".to_owned(),
                            Value::from(derived_gross),
                        );
                        used_contract = true;
                    }
                }
                (OptionalWon::Valid(gross), OptionalWon::Absent) => {
                    if let Some(terms) = contract
                        && terms.covers_full_period
                        && let Some(contract_base) = terms.monthly_base_won
                        && contract_base
                            .checked_add(overtime)
                            .and_then(|v| v.checked_add(meal))
                            .is_some_and(|total| total <= gross)
                    {
                        payroll.insert("base_pay_won".to_owned(), Value::from(contract_base));
                        used_contract = true;
                    }
                }
                _ => unreachable!("malformed fields already rejected"),
            }
        }
        updated.push(row);
    }
    Ok((updated, used_contract))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
    fn monthly_and_exact_annual_contracts_convert_without_floats() {
        assert_eq!(
            monthly_base_from_contract("MONTHLY", 3_500_000),
            Some(3_500_000)
        );
        assert_eq!(
            monthly_base_from_contract("ANNUAL", 48_000_000),
            Some(4_000_000)
        );
        assert_eq!(monthly_base_from_contract("ANNUAL", 40_000_000), None);
        assert_eq!(monthly_base_from_contract("HOURLY", 15_000), None);
    }

    #[test]
    fn contract_fallback_preserves_tax_gate_and_fills_missing_gross() {
        let terms = contract_terms(3_200_000, true);
        let without_tax = vec![json!({ "payroll": { "meal_allowance_won": 200_000 } })];
        let (unchanged, used) =
            apply_contract_terms_to_canonical_rows(without_tax, Some(&terms)).unwrap();
        assert!(!used);
        assert!(
            unchanged[0]["payroll"]
                .get("monthly_gross_pay_won")
                .is_none()
        );

        let with_tax = vec![json!({
            "payroll": {
                "meal_allowance_won": 200_000,
                "nts_tax_row": tax_row()
            }
        })];
        let (filled, used) =
            apply_contract_terms_to_canonical_rows(with_tax, Some(&terms)).unwrap();
        assert!(used);
        assert_eq!(filled[0]["payroll"]["base_pay_won"], 3_200_000);
        assert_eq!(filled[0]["payroll"]["monthly_gross_pay_won"], 3_400_000);
    }

    #[test]
    fn import_base_precedes_contract_and_derives_gross_even_without_contract() {
        let terms = contract_terms(4_500_000, true);
        let row = || {
            vec![json!({
                "payroll": {
                    "base_pay_won": 3_000_000,
                    "overtime_pay_won": 250_000,
                    "meal_allowance_won": 200_000,
                    "nts_tax_row": tax_row()
                }
            })]
        };
        let (with_contract, used_with) =
            apply_contract_terms_to_canonical_rows(row(), Some(&terms)).unwrap();
        assert!(!used_with);
        assert_eq!(with_contract[0]["payroll"]["base_pay_won"], 3_000_000);
        assert_eq!(
            with_contract[0]["payroll"]["monthly_gross_pay_won"],
            3_450_000
        );

        let (without_contract, used_without) =
            apply_contract_terms_to_canonical_rows(row(), None).unwrap();
        assert!(!used_without);
        assert_eq!(without_contract[0]["payroll"]["base_pay_won"], 3_000_000);
        assert_eq!(
            without_contract[0]["payroll"]["monthly_gross_pay_won"],
            3_450_000
        );
    }

    #[test]
    fn rejects_malformed_fields_partial_period_fallback_and_irreconcilable_taxable() {
        let full = contract_terms(3_200_000, true);
        let partial = contract_terms(3_200_000, false);

        for bad in [
            json!({ "payroll": { "monthly_gross_pay_won": "3000000", "nts_tax_row": tax_row() } }),
            json!({ "payroll": { "base_pay_won": -100, "nts_tax_row": tax_row() } }),
            json!({ "payroll": { "overtime_pay_won": 1.5, "nts_tax_row": tax_row() } }),
            json!({ "payroll": { "meal_allowance_won": -1, "nts_tax_row": tax_row() } }),
            json!({ "payroll": { "taxable_won": "bad", "nts_tax_row": tax_row() } }),
        ] {
            assert_eq!(
                apply_contract_terms_to_canonical_rows(vec![bad], Some(&full)).unwrap_err(),
                "SOURCE_AMOUNTS_INVALID"
            );
        }

        let needs_proration = vec![json!({
            "payroll": { "meal_allowance_won": 200_000, "nts_tax_row": tax_row() }
        })];
        assert_eq!(
            apply_contract_terms_to_canonical_rows(needs_proration, Some(&partial)).unwrap_err(),
            "CONTRACT_TERMS_REQUIRES_PRORATION"
        );

        let irreconcilable = vec![json!({
            "payroll": {
                "meal_allowance_won": 200_000,
                "taxable_won": 3_500_000,
                "nts_tax_row": tax_row()
            }
        })];
        assert_eq!(
            apply_contract_terms_to_canonical_rows(irreconcilable, Some(&full)).unwrap_err(),
            "CONTRACT_FALLBACK_GROSS_IRRECONCILABLE"
        );
    }

    #[test]
    fn gross_present_backfills_contract_base_only_when_components_fit_within_gross() {
        let full = contract_terms(3_200_000, true);
        let fits = vec![json!({
            "payroll": {
                "monthly_gross_pay_won": 3_500_000,
                "overtime_pay_won": 100_000,
                "meal_allowance_won": 200_000,
                "nts_tax_row": tax_row()
            }
        })];
        let (filled, used) = apply_contract_terms_to_canonical_rows(fits, Some(&full)).unwrap();
        assert!(used);
        assert_eq!(filled[0]["payroll"]["base_pay_won"], 3_200_000);

        let overflows = vec![json!({
            "payroll": {
                "monthly_gross_pay_won": 3_400_000,
                "overtime_pay_won": 100_000,
                "meal_allowance_won": 200_000,
                "nts_tax_row": tax_row()
            }
        })];
        let (kept, used_overflow) =
            apply_contract_terms_to_canonical_rows(overflows, Some(&full)).unwrap();
        assert!(!used_overflow);
        assert!(kept[0]["payroll"].get("base_pay_won").is_none());
    }
}
