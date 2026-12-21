// SPDX-License-Identifier: LicenseRef-Proprietary
use console_payroll_domain::VerifiedNtsTaxRow;
use console_payroll_domain::earned_withholding::MonthlyWithholdingFacts;
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// Income Tax Act Art. 12(3) non-taxable monthly meal allowance ceiling in KRW.
pub const MEAL_NONTAXABLE_CAP_WON: i64 = 200_000;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct SourceAmounts {
    pub(super) gross_won: i64,
    pub(super) base_pay_won: Option<i64>,
    pub(super) overtime_pay_won: Option<i64>,
    pub(super) meal_allowance_won: Option<i64>,
    pub(super) taxable_won: Option<i64>,
    pub(super) pension_standard_monthly_income_won: Option<i64>,
    pub(super) tax_row: VerifiedNtsTaxRow,
    pub(super) resident_monthly_annex: Option<MonthlyWithholdingFacts>,
    pub(super) certified_taxable_won: Option<i64>,
}

pub(super) fn select_source_amounts(
    canonical_rows: &[Value],
) -> Result<SourceAmounts, &'static str> {
    let mut results = canonical_rows.iter().filter_map(extract_source_amounts);
    let Some(first) = results.next() else {
        return Err("SOURCE_AMOUNTS_NOT_MATERIALIZED");
    };
    let first = first?;
    for next in results {
        let next = next?;
        if next != first {
            return Err("SOURCE_AMOUNTS_CONFLICTING");
        }
    }
    Ok(first)
}

fn optional_non_negative_won(payroll: &Value, key: &str) -> Result<Option<i64>, &'static str> {
    match payroll.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match value.as_i64() {
            Some(amount) if amount >= 0 => Ok(Some(amount)),
            _ => Err("SOURCE_AMOUNTS_INVALID"),
        },
    }
}

fn extract_source_amounts(canonical_row: &Value) -> Option<Result<SourceAmounts, &'static str>> {
    let payroll = canonical_row.get("payroll").filter(|v| !v.is_null())?;
    let tax = payroll.get("nts_tax_row").filter(|v| !v.is_null())?;
    let gross_val = payroll
        .get("monthly_gross_pay_won")
        .filter(|v| !v.is_null())?;
    let Some(gross_won) = gross_val.as_i64().filter(|&v| v >= 0) else {
        return Some(Err("SOURCE_AMOUNTS_INVALID"));
    };
    let table_version = tax.get("table_version")?.as_str()?.to_owned();
    let monthly_income_tax_won = tax.get("monthly_income_tax_won")?.as_i64()?;
    let local_income_tax_won = tax.get("local_income_tax_won")?.as_i64()?;
    let base_pay_won = match optional_non_negative_won(payroll, "base_pay_won") {
        Ok(value) => value,
        Err(err) => return Some(Err(err)),
    };
    let overtime_pay_won = match optional_non_negative_won(payroll, "overtime_pay_won") {
        Ok(value) => value,
        Err(err) => return Some(Err(err)),
    };
    let meal_allowance_won = match optional_non_negative_won(payroll, "meal_allowance_won") {
        Ok(value) => value,
        Err(err) => return Some(Err(err)),
    };
    let explicit_taxable_won = match optional_non_negative_won(payroll, "taxable_won") {
        Ok(value) => value,
        Err(err) => return Some(Err(err)),
    };
    let pension_standard_monthly_income_won =
        match optional_non_negative_won(payroll, "pension_standard_monthly_income_won") {
            Ok(value) => value,
            Err(err) => return Some(Err(err)),
        };
    let certified_taxable_won = match optional_non_negative_won(tax, "certified_taxable_won") {
        Ok(value) => value,
        Err(err) => return Some(Err(err)),
    };
    let resident_monthly_annex = match payroll.get("resident_monthly_annex") {
        None | Some(Value::Null) => None,
        Some(value) => match serde_json::from_value::<MonthlyWithholdingFacts>(value.clone()) {
            Ok(facts) => Some(facts),
            Err(_) => return Some(Err("SOURCE_AMOUNTS_INVALID")),
        },
    };
    let component_sum = [base_pay_won, overtime_pay_won, meal_allowance_won]
        .into_iter()
        .flatten()
        .try_fold(0_i64, i64::checked_add);
    if !component_sum.is_some_and(|sum| sum <= gross_won) {
        return Some(Err("SOURCE_AMOUNTS_INVALID"));
    }
    if explicit_taxable_won.is_some_and(|taxable| taxable > gross_won) {
        return Some(Err("SOURCE_AMOUNTS_INVALID"));
    }
    let taxable_won = explicit_taxable_won.or_else(|| {
        meal_allowance_won.and_then(|meal| gross_won.checked_sub(meal.min(MEAL_NONTAXABLE_CAP_WON)))
    });
    Some(Ok(SourceAmounts {
        gross_won,
        base_pay_won,
        overtime_pay_won,
        meal_allowance_won,
        taxable_won,
        pension_standard_monthly_income_won,
        tax_row: VerifiedNtsTaxRow {
            table_version,
            monthly_income_tax_won,
            local_income_tax_won,
        },
        resident_monthly_annex,
        certified_taxable_won,
    }))
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn insert_line_calculation_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    line_id: Uuid,
    version: i32,
    gross_won: i64,
    deductions: &[Value],
    total_deductions_won: i64,
    net_won: i64,
    tax_table_version: &str,
    breakdown: [Option<i64>; 4],
    employer_contributions: Option<Value>,
    earning_items: Option<sqlx::types::Json<Vec<console_payroll_domain::earnings::StatementItem>>>,
    retro_adjustment_won: i64,
    wage_source_kind: &str,
    provisional_rate_codes: &[&str],
    (insurance_basis_won, pension_standard_monthly_income_won): (i64, Option<i64>),
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO payroll_line_calculations \
         (org_id, run_id, line_id, version, gross_won, deductions, \
          total_deductions_won, net_won, tax_table_version, \
          base_pay_won, overtime_pay_won, meal_allowance_won, taxable_won, \
          employer_contributions, retro_adjustment_won, wage_source_kind, \
          provisional_rate_codes, insurance_basis_won, pension_standard_monthly_income_won, earning_items) \
         SELECT l.org_id, l.run_id, l.id, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18 \
         FROM payroll_draft_lines l WHERE l.id = $1",
    )
    .bind(line_id)
    .bind(version)
    .bind(gross_won)
    .bind(Value::Array(deductions.to_vec()))
    .bind(total_deductions_won)
    .bind(net_won)
    .bind(tax_table_version)
    .bind(breakdown[0])
    .bind(breakdown[1])
    .bind(breakdown[2])
    .bind(breakdown[3])
    .bind(employer_contributions)
    .bind(retro_adjustment_won)
    .bind(wage_source_kind)
    .bind(provisional_rate_codes)
    .bind(insurance_basis_won)
    .bind(pension_standard_monthly_income_won)
    .bind(earning_items)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::select_source_amounts;
    use serde_json::json;

    fn tax_row() -> serde_json::Value {
        json!({
            "table_version": "2026-06",
            "monthly_income_tax_won": 74_350,
            "local_income_tax_won": 7_430,
        })
    }

    #[test]
    fn meal_allowance_nontaxable_derivation_caps_at_200_000_won() {
        let row = json!({
            "payroll": {
                "monthly_gross_pay_won": 3_300_000,
                "base_pay_won": 3_000_000,
                "meal_allowance_won": 300_000,
                "nts_tax_row": tax_row(),
            }
        });
        let parsed = select_source_amounts(&[row]).unwrap();
        assert_eq!(parsed.taxable_won, Some(3_100_000));

        let at_cap = json!({
            "payroll": {
                "monthly_gross_pay_won": 3_200_000,
                "base_pay_won": 3_000_000,
                "meal_allowance_won": 200_000,
                "nts_tax_row": tax_row(),
            }
        });
        assert_eq!(
            select_source_amounts(&[at_cap]).unwrap().taxable_won,
            Some(3_000_000)
        );
    }

    #[test]
    fn rejects_inconsistent_component_and_taxable_totals() {
        let components_exceed_gross = json!({
            "payroll": {
                "monthly_gross_pay_won": 3_000_000,
                "base_pay_won": 2_800_000,
                "overtime_pay_won": 200_000,
                "meal_allowance_won": 100_000,
                "nts_tax_row": tax_row(),
            }
        });
        assert_eq!(
            select_source_amounts(&[components_exceed_gross]).unwrap_err(),
            "SOURCE_AMOUNTS_INVALID"
        );

        let taxable_exceeds_gross = json!({
            "payroll": {
                "monthly_gross_pay_won": 3_000_000,
                "taxable_won": 3_100_000,
                "nts_tax_row": tax_row(),
            }
        });
        assert_eq!(
            select_source_amounts(&[taxable_exceeds_gross]).unwrap_err(),
            "SOURCE_AMOUNTS_INVALID"
        );
    }
}
