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
}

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
/// `[period_start, period_end]`.
pub async fn active_contract_terms_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    employee_id: Uuid,
    period_start: Date,
    period_end: Date,
) -> Result<Option<ActiveContractTerms>, LifecycleError> {
    let row = sqlx::query(
        r#"
        SELECT c.id, c.pay_unit, c.wage_won, c.weekly_minutes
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
        LIMIT 1
        "#,
    )
    .bind(employee_id)
    .bind(period_start)
    .bind(period_end)
    .fetch_optional(tx.as_mut())
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };
    let pay_unit: String = row.try_get("pay_unit")?;
    let wage_won: i64 = row.try_get("wage_won")?;
    let monthly_base_won = monthly_base_from_contract(&pay_unit, wage_won);
    Ok(Some(ActiveContractTerms {
        contract_id: row.try_get("id")?,
        pay_unit,
        wage_won,
        weekly_minutes: row.try_get("weekly_minutes")?,
        monthly_base_won,
    }))
}

/// Enriches canonical import rows with authoritative contract base pay when
/// the import row supplies a verified NTS tax row without an explicit monthly
/// gross or base figure. Never fabricates an NTS tax row.
#[must_use]
pub fn apply_contract_terms_to_canonical_rows(
    rows: Vec<Value>,
    contract: Option<&ActiveContractTerms>,
) -> (Vec<Value>, bool) {
    let Some(base_won) = contract.and_then(|c| c.monthly_base_won) else {
        return (rows, false);
    };
    let mut used_contract = false;
    let updated = rows
        .into_iter()
        .map(|mut row| {
            if let Some(payroll) = row.get_mut("payroll").and_then(Value::as_object_mut)
                && payroll.get("nts_tax_row").is_some()
            {
                let has_gross = payroll
                    .get("monthly_gross_pay_won")
                    .and_then(Value::as_i64)
                    .is_some();
                let has_base = payroll
                    .get("base_pay_won")
                    .and_then(Value::as_i64)
                    .is_some();
                if !has_base {
                    payroll.insert("base_pay_won".to_owned(), Value::from(base_won));
                    used_contract = true;
                }
                if !has_gross {
                    let overtime = payroll
                        .get("overtime_pay_won")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let meal = payroll
                        .get("meal_allowance_won")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    if let Some(total) = base_won
                        .checked_add(overtime)
                        .and_then(|v| v.checked_add(meal))
                    {
                        payroll.insert("monthly_gross_pay_won".to_owned(), Value::from(total));
                        used_contract = true;
                    }
                }
            }
            row
        })
        .collect();
    (updated, used_contract)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        let terms = ActiveContractTerms {
            contract_id: Uuid::nil(),
            pay_unit: "MONTHLY".into(),
            wage_won: 3_200_000,
            weekly_minutes: Some(2400),
            monthly_base_won: Some(3_200_000),
        };
        let without_tax = vec![json!({ "payroll": { "meal_allowance_won": 200_000 } })];
        let (unchanged, used) = apply_contract_terms_to_canonical_rows(without_tax, Some(&terms));
        assert!(!used);
        assert!(
            unchanged[0]["payroll"]
                .get("monthly_gross_pay_won")
                .is_none()
        );

        let with_tax = vec![json!({
            "payroll": {
                "meal_allowance_won": 200_000,
                "nts_tax_row": {
                    "table_version": "2026-01",
                    "monthly_income_tax_won": 90_000,
                    "local_income_tax_won": 9_000
                }
            }
        })];
        let (filled, used) = apply_contract_terms_to_canonical_rows(with_tax, Some(&terms));
        assert!(used);
        assert_eq!(filled[0]["payroll"]["base_pay_won"], 3_200_000);
        assert_eq!(filled[0]["payroll"]["monthly_gross_pay_won"], 3_400_000);
    }
}
