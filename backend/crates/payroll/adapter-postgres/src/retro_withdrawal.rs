// SPDX-License-Identifier: LicenseRef-Proprietary
//! Withdrawing an adjustment: the exact reversal of one earlier row of the same run,
//! recorded once. It is how an adjustment for someone the close dropped from the run
//! stops blocking submission, since the table only takes inserts.

use console_payroll_domain::retro::RetroDelta;
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::{CreateRetroAdjustmentInput, Planned};
use crate::lifecycle::LifecycleError;

pub(super) async fn plan_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    original: Uuid,
    input: &CreateRetroAdjustmentInput,
    typed: RetroDelta,
    source_groups: &[Uuid],
) -> Result<Planned, LifecycleError> {
    let Some(row) = sqlx::query(
        "SELECT employee_id, adjustment_kind, source_period, source_period_end, delta_base_won, delta_overtime_won, \
                delta_other_taxable_won, delta_nontaxable_won, withdraws_adjustment_id, \
                source_run_id, settled_codes, \
                EXISTS (SELECT 1 FROM payroll_retro_adjustments w \
                        WHERE w.org_id = r.org_id AND w.withdraws_adjustment_id = r.id) AS withdrawn \
         FROM payroll_retro_adjustments r WHERE r.run_id = $1 AND r.id = $2 \
           AND (r.source_run_id IS NULL OR EXISTS (SELECT 1 FROM payroll_draft_runs src \
             WHERE src.org_id = r.org_id AND src.id = r.source_run_id \
               AND (src.pay_group_id IS NULL OR src.pay_group_id = ANY($3))))",
    )
    .bind(run_id)
    .bind(original)
    .bind(source_groups)
    .fetch_optional(tx.as_mut())
    .await?
    else {
        return Err(LifecycleError::Validation(
            "the adjustment to withdraw is not on this payroll run".into(),
        ));
    };
    if row
        .try_get::<Option<Uuid>, _>("withdraws_adjustment_id")?
        .is_some()
    {
        return Err(LifecycleError::Validation(
            "a withdrawal is not itself withdrawn".into(),
        ));
    }
    if row.try_get::<bool, _>("withdrawn")? {
        return Err(LifecycleError::InvalidState(
            "this adjustment is already withdrawn".into(),
        ));
    }
    let employee_id: Uuid = row.try_get("employee_id")?;
    let adjustment_kind: String = row.try_get("adjustment_kind")?;
    let source_period: String = row.try_get("source_period")?;
    // The reversal covers the original's months; naming them is optional.
    let source_period_end: Option<String> = row.try_get("source_period_end")?;
    if employee_id != input.employee_id
        || adjustment_kind != input.adjustment_kind.as_str()
        || source_period != input.source_period.trim()
        || input
            .source_period_end
            .as_deref()
            .is_some_and(|end| end.trim() != source_period_end.as_deref().unwrap_or(&source_period))
        || typed != RetroDelta::default()
        || input.source_run_id.is_some()
    {
        return Err(LifecycleError::Validation(
            "a withdrawal names the adjustment's person, kind and month, and no amount: \
             it reverses the original exactly"
                .into(),
        ));
    }
    let negate = |column: &str| -> Result<i64, LifecycleError> {
        Ok(row.try_get::<i64, _>(column)?.saturating_neg())
    };
    let settled_codes: Option<Value> = row.try_get("settled_codes")?;
    Ok(Planned {
        employee_id,
        adjustment_kind,
        source_period,
        source_period_end,
        delta: RetroDelta {
            delta_base_won: negate("delta_base_won")?,
            delta_overtime_won: negate("delta_overtime_won")?,
            delta_other_taxable_won: negate("delta_other_taxable_won")?,
            delta_nontaxable_won: negate("delta_nontaxable_won")?,
        },
        source_run_id: row.try_get("source_run_id")?,
        settled_codes: settled_codes.map(|codes| match codes {
            Value::Object(map) => Value::Object(
                map.into_iter()
                    .map(|(code, won)| {
                        (
                            code,
                            Value::from(won.as_i64().unwrap_or(0).saturating_neg()),
                        )
                    })
                    .collect(),
            ),
            other => other,
        }),
        withdraws_adjustment_id: Some(original),
        needs_active_line: false,
    })
}
