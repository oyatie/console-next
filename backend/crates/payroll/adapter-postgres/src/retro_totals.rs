// SPDX-License-Identifier: LicenseRef-Proprietary
//! Per-employee retro and settlement totals of a run, as its calculation folds them.

use std::collections::{HashMap, HashSet};

use console_payroll_domain::retro::{RetroDelta, aggregate_retro_adjustments};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::{ADJUSTMENT_KIND_PROVISIONAL_SETTLEMENT, EmployeeRunAdjustments};
use crate::lifecycle::LifecycleError;

pub async fn retro_totals_by_employee_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<HashMap<Uuid, EmployeeRunAdjustments>, LifecycleError> {
    let rows = sqlx::query(
        r#"
        SELECT employee_id, adjustment_kind, source_period,
               COALESCE(source_period_end, source_period) AS source_period_end,
               delta_base_won, delta_overtime_won,
               delta_other_taxable_won, delta_nontaxable_won
        FROM payroll_retro_adjustments
        WHERE run_id = $1
        ORDER BY created_at ASC, id ASC
        "#,
    )
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?;

    let mut retro_grouped: HashMap<Uuid, Vec<RetroDelta>> = HashMap::new();
    let mut taxable_by_months: HashMap<(Uuid, String, String), i64> = HashMap::new();
    let mut settlement_by_emp: HashMap<Uuid, i64> = HashMap::new();
    for row in rows {
        let employee_id: Uuid = row.try_get("employee_id")?;
        let kind: String = row.try_get("adjustment_kind")?;
        let delta = RetroDelta {
            delta_base_won: row.try_get("delta_base_won")?,
            delta_overtime_won: row.try_get("delta_overtime_won")?,
            delta_other_taxable_won: row.try_get("delta_other_taxable_won")?,
            delta_nontaxable_won: row.try_get("delta_nontaxable_won")?,
        };
        if kind == ADJUSTMENT_KIND_PROVISIONAL_SETTLEMENT {
            let won = delta
                .validate()
                .and_then(|d| d.total_gross_delta_won())
                .map_err(|err| LifecycleError::Validation(err.message))?;
            let slot = settlement_by_emp.entry(employee_id).or_insert(0);
            *slot = slot.checked_add(won).ok_or_else(|| {
                LifecycleError::Validation("provisional settlement overflow".into())
            })?;
        } else {
            let taxable = delta
                .taxable_won()
                .map_err(|err| LifecycleError::Validation(err.message))?;
            let month = taxable_by_months
                .entry((
                    employee_id,
                    row.try_get("source_period")?,
                    row.try_get("source_period_end")?,
                ))
                .or_insert(0);
            *month = month
                .checked_add(taxable)
                .ok_or_else(|| LifecycleError::Validation("retroactive taxable overflow".into()))?;
            retro_grouped.entry(employee_id).or_default().push(delta);
        }
    }
    let mut totals: HashMap<Uuid, EmployeeRunAdjustments> = HashMap::new();
    for (employee_id, items) in retro_grouped {
        let sum = aggregate_retro_adjustments(&items)
            .map_err(|err| LifecycleError::Validation(err.message))?;
        totals.entry(employee_id).or_default().retro = sum;
    }
    // The months covered by rows whose taxable retro is not withdrawn, each counted once.
    let mut covered: HashMap<Uuid, HashSet<String>> = HashMap::new();
    for ((employee_id, start, end), won) in taxable_by_months {
        if won != 0 {
            covered
                .entry(employee_id)
                .or_default()
                .extend(super::months::months(&start, &end));
        }
    }
    for (employee_id, months) in covered {
        totals.entry(employee_id).or_default().taxable_source_months = months.len();
    }
    for (employee_id, won) in settlement_by_emp {
        totals
            .entry(employee_id)
            .or_default()
            .provisional_settlement_won = won;
    }
    Ok(totals)
}
