// SPDX-License-Identifier: LicenseRef-Proprietary
use console_payroll_domain::VerifiedNtsTaxRow;
use console_payroll_domain::earned_withholding::MonthlyWithholdingFacts;
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// Income Tax Act Art. 12(3) non-taxable monthly meal allowance ceiling in KRW.
pub const MEAL_NONTAXABLE_CAP_WON: i64 = 200_000;

pub(super) fn taxable_basis(gross: i64, taxable: Option<i64>, meal: Option<i64>) -> Option<i64> {
    taxable.or_else(|| meal.and_then(|n| gross.checked_sub(n.min(MEAL_NONTAXABLE_CAP_WON))))
}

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
    let taxable_won = taxable_basis(gross_won, explicit_taxable_won, meal_allowance_won);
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

/// What one line's calculation stores.
#[derive(serde::Serialize)]
pub(super) struct LineCalculation {
    pub line_id: Uuid,
    pub gross_won: i64,
    pub deductions: Vec<Value>,
    pub total_deductions_won: i64,
    pub net_won: i64,
    pub tax_table_version: String,
    pub base_pay_won: Option<i64>,
    pub overtime_pay_won: Option<i64>,
    pub meal_allowance_won: Option<i64>,
    pub taxable_won: Option<i64>,
    pub employer_contributions: Option<Value>,
    pub retro_adjustment_won: i64,
    pub wage_source_kind: &'static str,
    pub provisional_rate_codes: Vec<&'static str>,
    pub insurance_basis_won: i64,
    pub pension_standard_monthly_income_won: Option<i64>,
    pub earning_items: Option<Vec<console_payroll_domain::earnings::StatementItem>>,
}

/// Writes one calculation version of the lines, in one statement however many there are, with the
/// unit and title each payslip prints as they stood at the run's period end: the line's period-end
/// department under the name its
/// last revision before then gave it (a unit named only later reads its name at calculation),
/// and the title a later title change left. The line's placement already carries the
/// period-end department.
/// shortcut: a job title's label has no history, so a title renamed after the period end
/// prints its new label; upgrade when job title labels keep revisions.
pub(super) async fn insert_calculations_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    version: i32,
    lines: &[LineCalculation],
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO payroll_line_calculations \
         (org_id, run_id, line_id, version, gross_won, deductions, \
          total_deductions_won, net_won, tax_table_version, \
          base_pay_won, overtime_pay_won, meal_allowance_won, taxable_won, \
          employer_contributions, retro_adjustment_won, wage_source_kind, \
          provisional_rate_codes, insurance_basis_won, pension_standard_monthly_income_won, \
          labels_as_of, org_unit_label, org_unit_revision, position_label, earning_items) \
         SELECT l.org_id, l.run_id, l.id, $1, n.gross_won, n.deductions, \
                n.total_deductions_won, n.net_won, n.tax_table_version, \
                n.base_pay_won, n.overtime_pay_won, n.meal_allowance_won, n.taxable_won, \
                n.employer_contributions, n.retro_adjustment_won, n.wage_source_kind, \
                n.provisional_rate_codes, n.insurance_basis_won, n.pension_standard_monthly_income_won, \
                r.period_end, COALESCE(NULLIF(ou.attributes->>'name', ''), NULLIF(e.org_unit, '')), ou.version, \
                COALESCE(NULLIF(jt.label, ''), NULLIF(e.position, '')), n.earning_items \
         FROM jsonb_to_recordset($2) AS n( \
             line_id uuid, gross_won bigint, deductions jsonb, total_deductions_won bigint, net_won bigint, \
             tax_table_version text, base_pay_won bigint, overtime_pay_won bigint, meal_allowance_won bigint, \
             taxable_won bigint, employer_contributions jsonb, retro_adjustment_won bigint, wage_source_kind text, \
             provisional_rate_codes text[], insurance_basis_won bigint, \
             pension_standard_monthly_income_won bigint, earning_items jsonb) \
         JOIN payroll_draft_lines l ON l.id = n.line_id \
         JOIN payroll_draft_runs r ON r.org_id = l.org_id AND r.id = l.run_id \
         LEFT JOIN employees e ON e.org_id = l.org_id AND e.id = l.employee_id \
         LEFT JOIN LATERAL ( \
             SELECT v.attributes, v.version FROM org_unit_revisions v \
             WHERE v.org_id = l.org_id AND v.org_unit_id = COALESCE(l.org_unit_id, e.org_unit_id) \
             ORDER BY v.created_at < ((r.period_end + 1)::timestamp AT TIME ZONE 'Asia/Seoul') DESC, v.version DESC LIMIT 1 \
         ) ou ON TRUE \
         LEFT JOIN LATERAL ( \
             SELECT h.from_job_title_id FROM employee_lifecycle_events h \
             WHERE h.org_id = e.org_id AND h.employee_id = e.id AND h.state = 'APPLIED' AND h.event_type <> 'RESCIND' \
               AND h.to_job_title_id IS DISTINCT FROM h.from_job_title_id AND h.to_job_title_id IS NOT NULL \
               AND entity_try_iso_date(h.effective_date) > r.period_end \
               AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events x \
                               WHERE x.org_id = h.org_id AND x.voids_event_id = h.id AND x.state = 'APPLIED') \
             ORDER BY entity_try_iso_date(h.effective_date), h.created_at, h.id LIMIT 1 \
         ) title ON TRUE \
         LEFT JOIN job_titles jt ON jt.org_id = l.org_id AND jt.id = COALESCE(title.from_job_title_id, e.job_title_id)",
    )
    .bind(version)
    .bind(sqlx::types::Json(lines))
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
