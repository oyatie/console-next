// SPDX-License-Identifier: LicenseRef-Proprietary
//! Read the employee's issued withholding by the year the wages were earned in: the year the
//! base period ends in, whichever year they are paid in. A statement is useful evidence, not
//! a determination of annual tax liability.
// shortcut: a period over New Year counts whole in the year it ends in, split by the days worked
// when a line keeps what each day earned.
use crate::{PgPayrollError, exports::itemize_ledger_deductions};
use console_kernel_core::{KernelError, OrgId, UserId};
use console_payroll_domain::earnings::StatementItem;
use serde::Serialize;
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use std::collections::BTreeMap;
use time::{Date, Month};
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct AnnualWithholding {
    pub year: i32,
    pub employers: Vec<EmployerWithholding>,
    pub unresolved_count: usize,
}

#[derive(Debug, Serialize)]
pub struct EmployerWithholding {
    pub legal_entity_id: Uuid,
    /// The last name an issued payslip stated; none did while the registration was unconfirmed.
    pub company: Option<String>,
    pub amounts: Amounts,
    pub receipts: Vec<Receipt>,
}

#[derive(Debug, Serialize)]
pub struct Receipt {
    pub document_id: Uuid,
    pub month: String,
    pub calculation_version: i32,
    pub amounts: Amounts,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Amounts {
    pub gross_won: i64,
    pub income_tax_won: i64,
    pub local_income_tax_won: i64,
}

impl Amounts {
    fn add(self, line: Self) -> Result<Self, KernelError> {
        // OpenAPI integer amounts are read as JS numbers. Never send a rounded won.
        let exact = |a: i64, b: i64| {
            a.checked_add(b)
                .filter(|v| (0..=9_007_199_254_740_991).contains(v))
                .ok_or_else(|| KernelError::conflict("issued amount is outside the exact range"))
        };
        Ok(Self {
            gross_won: exact(self.gross_won, line.gross_won)?,
            income_tax_won: exact(self.income_tax_won, line.income_tax_won)?,
            local_income_tax_won: exact(self.local_income_tax_won, line.local_income_tax_won)?,
        })
    }
}

fn reconcile(gross: i64, net: i64, total: i64, items: &Value) -> Option<Amounts> {
    let lines = items.as_array()?;
    for code in ["INCOME_TAX", "LOCAL_INCOME_TAX"] {
        if lines.iter().filter(|line| line["code"] == code).count() != 1 {
            return None;
        }
    }
    let sum = lines.iter().try_fold(0_i128, |sum, line| {
        line["code"]
            .as_str()
            .filter(|code| !code.trim().is_empty())?;
        sum.checked_add(i128::from(line["amount_won"].as_i64()?))
    })?;
    if sum != i128::from(total) || gross.checked_sub(total) != Some(net) {
        return None;
    }
    let columns = itemize_ledger_deductions(Some(items), Some(total)).ok()?;
    let amounts = Amounts {
        gross_won: gross,
        income_tax_won: columns.income_tax_won,
        local_income_tax_won: columns.local_income_tax_won,
    };
    Amounts::default().add(amounts).ok()
}

/// The caller proves employee self-read in this same tenant snapshot. Require
/// the immutable recipient as well. An old document must never follow a
/// reassigned employee link into another user's annual summary.
pub async fn annual_withholding_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    employee: Uuid,
    year: i32,
) -> Result<AnnualWithholding, PgPayrollError> {
    if !(1000..=9998).contains(&year) {
        return Err(KernelError::validation("a four-digit year is required").into());
    }
    let start = |y| {
        Date::from_calendar_date(y, Month::January, 1)
            .map_err(|_| KernelError::validation("invalid year"))
    };
    let rows = sqlx::query(
        r#"SELECT i.id, l.legal_entity_id,
                  NULLIF(NULLIF(btrim(i.payload->>'employee_company'),''),'UNKNOWN_COMPANY') AS company,
                  to_char(r.attribution_month, 'YYYY-MM') AS month,
                  c.version, c.gross_won, c.net_won, c.total_deductions_won, c.deductions,
                  c.earning_items, c.base_pay_won, c.overtime_pay_won, c.meal_allowance_won,
                  c.retro_adjustment_won,
                  (i.source_kind='payroll_run' AND i.source_id=r.id::text
                   AND i.payload->>'run_id'=r.id::text AND i.payload->>'line_id'=d.line_id::text
                   AND i.payload->>'attribution_month'=to_char(r.attribution_month,'YYYY-MM')
                   AND i.payload->'gross_won'=to_jsonb(c.gross_won)
                   AND i.payload->'net_won'=to_jsonb(c.net_won)
                   AND i.payload->'total_deductions_won'=to_jsonb(c.total_deductions_won)
                   AND i.payload->>'tax_table_version'=c.tax_table_version
                   AND i.payload->'deductions'=c.deductions
                   AND (NOT i.payload ? 'earning_items' OR i.payload->'earning_items'=c.earning_items)
                   AND (c.earning_items IS NULL OR (
                     i.payload->'base_pay_won'=to_jsonb(c.base_pay_won)
                     AND i.payload->'overtime_pay_won'=to_jsonb(c.overtime_pay_won)
                     AND i.payload->'meal_allowance_won'=to_jsonb(c.meal_allowance_won)
                     AND i.payload->'retro_adjustment_won'=to_jsonb(c.retro_adjustment_won)))
                   AND l.calculation_status <> 'VOID') IS TRUE AS matches
           FROM payroll_payslip_deliveries d
           JOIN inbox_docs i ON (i.org_id,i.id)=(d.org_id,d.inbox_doc_id)
           JOIN payroll_draft_runs r ON (r.org_id,r.id)=(d.org_id,d.run_id)
           LEFT JOIN payroll_draft_lines l ON (l.org_id,l.id,l.run_id,l.employee_id)
                =(d.org_id,d.line_id,d.run_id,d.employee_id)
           LEFT JOIN payroll_line_calculations c ON (c.org_id,c.run_id,c.line_id)
                =(d.org_id,d.run_id,d.line_id)
                AND to_jsonb(c.version)=i.payload->'calculation_version'
           WHERE d.org_id=$1 AND d.employee_id=$2 AND i.recipient_user_id=$3
             AND i.kind='payslip' AND r.status='ISSUED'
             AND r.period_end>=$4 AND r.period_end<$5
           ORDER BY r.attribution_month,d.issued_at,d.inbox_doc_id"#,
    )
    .bind(org.as_uuid())
    .bind(employee)
    .bind(actor.as_uuid())
    .bind(start(year)?)
    .bind(start(year + 1)?)
    .fetch_all(tx.as_mut())
    .await?;

    let mut employers = BTreeMap::<Uuid, EmployerWithholding>::new();
    let mut unresolved_count = 0;
    for row in rows {
        let entity: Option<Uuid> = row.try_get("legal_entity_id")?;
        let company: Option<String> = row.try_get("company")?;
        let month: Option<String> = row.try_get("month")?;
        let (Some(entity), Some(month), true) = (entity, month, row.try_get::<bool, _>("matches")?)
        else {
            unresolved_count += 1;
            continue;
        };
        if let Some(value) = row.try_get::<Option<Value>, _>("earning_items")? {
            let Ok(items) = serde_json::from_value::<Vec<StatementItem>>(value) else {
                unresolved_count += 1;
                continue;
            };
            if !StatementItem::matches_calculation(
                &items,
                row.try_get("base_pay_won")?,
                row.try_get("overtime_pay_won")?,
                row.try_get("meal_allowance_won")?,
                row.try_get("retro_adjustment_won")?,
                row.try_get("gross_won")?,
            ) {
                unresolved_count += 1;
                continue;
            }
        }
        let Some(amounts) = reconcile(
            row.try_get("gross_won")?,
            row.try_get("net_won")?,
            row.try_get("total_deductions_won")?,
            &row.try_get("deductions")?,
        ) else {
            unresolved_count += 1;
            continue;
        };
        let employer = employers
            .entry(entity)
            .or_insert_with(|| EmployerWithholding {
                legal_entity_id: entity,
                company: None,
                amounts: Amounts::default(),
                receipts: Vec::new(),
            });
        employer.company = company.or(employer.company.take());
        employer.amounts = employer.amounts.add(amounts)?;
        employer.receipts.push(Receipt {
            document_id: row.try_get("id")?,
            month,
            calculation_version: row.try_get("version")?,
            amounts,
        });
    }
    // One unreadable receipt may belong to any of the listed employers. API
    // clients must not be able to mistake a partial sum for a complete year.
    if unresolved_count > 0 {
        employers.clear();
    }
    Ok(AnnualWithholding {
        year,
        employers: employers.into_values().collect(),
        unresolved_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn explicit_zero_is_different_from_an_absent_or_ambiguous_tax() {
        let income = json!({"code":"INCOME_TAX","amount_won":0});
        let local = json!({"code":"LOCAL_INCOME_TAX","amount_won":0});
        assert!(reconcile(90, 90, 0, &json!([income, local])).is_some());
        for incomplete in [
            json!([income]),
            json!([local]),
            json!([income, income, local]),
            json!([income, local, local]),
            json!([income, {"code":"LOCAL_INCOME_TAX","amount_won":0.5}]),
            json!([income, local, {"code":"OTHER"}]),
            json!([income, local, {"amount_won":0}]),
        ] {
            assert!(reconcile(90, 90, 0, &incomplete).is_none());
        }
    }

    #[test]
    fn require_exact_reconciliation_and_never_round_an_annual_total() {
        let lines = json!([
            {"code":"INCOME_TAX","amount_won":10},
            {"code":"LOCAL_INCOME_TAX","amount_won":1},
            {"code":"PROVISIONAL_SETTLEMENT","amount_won":-2}
        ]);
        let amounts = reconcile(100, 91, 9, &lines);
        assert_eq!(
            amounts.map(|a| (a.gross_won, a.income_tax_won, a.local_income_tax_won)),
            Some((100, 10, 1))
        );
        assert!(reconcile(100, 90, 9, &lines).is_none());
        assert!(reconcile(100, 90, 10, &lines).is_none());
        let max = Amounts {
            gross_won: 9_007_199_254_740_991,
            ..Amounts::default()
        };
        assert!(max.add(Amounts::default()).is_ok());
        assert!(max.add(max).is_err());
        assert!(
            max.add(Amounts {
                gross_won: i64::MAX,
                ..Amounts::default()
            })
            .is_err()
        );
    }
}
