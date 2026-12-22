// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{
    Planned, RetroAdjustmentRow,
    invalidation::{
        invalidate_calculated_run_for_retro_in_tx, invalidate_stale_line_for_retro_in_tx,
    },
};
use crate::lifecycle::LifecycleError;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

pub(super) async fn insert_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    (org_id, run_id, actor_user_id, status): (Uuid, Uuid, Uuid, &str),
    planned: Planned,
    reason: String,
) -> Result<RetroAdjustmentRow, LifecycleError> {
    let Planned {
        employee_id,
        adjustment_kind,
        source_period,
        source_period_end,
        delta,
        source_run_id,
        settled_codes,
        withdraws_adjustment_id,
        needs_active_line,
    } = planned;
    let member: Option<(String, Option<String>)> = sqlx::query_as(
        r#"
        SELECT l.employee_display_name, e.employee_number
        FROM payroll_draft_lines l
        LEFT JOIN employees e ON e.org_id = l.org_id AND e.id = l.employee_id
        WHERE l.run_id = $1 AND l.employee_id = $2 AND l.calculation_status <> 'VOID'
        LIMIT 1
        "#,
    )
    .bind(run_id)
    .bind(employee_id)
    .fetch_optional(tx.as_mut())
    .await?;
    let active_line = member.is_some();
    let (employee_display_name, employee_number) = match member {
        Some(found) => found,
        None if !needs_active_line => {
            sqlx::query_as(
                "SELECT COALESCE(console_employee_facts($1, $2)->>'legal_name', ''), \
                    (SELECT e.employee_number FROM employees e WHERE e.org_id = $1 AND e.id = $2)",
            )
            .bind(org_id)
            .bind(employee_id)
            .fetch_one(tx.as_mut())
            .await?
        }
        None => {
            return Err(LifecycleError::Validation(
                "employee is not an active line in this payroll run".into(),
            ));
        }
    };

    let row = sqlx::query(
        r#"
        INSERT INTO payroll_retro_adjustments (
            org_id, run_id, employee_id, adjustment_kind, source_period, reason,
            delta_base_won, delta_overtime_won, delta_other_taxable_won, delta_nontaxable_won,
            created_by, withdraws_adjustment_id, source_run_id, settled_codes, source_period_end
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)
        RETURNING id, created_at
        "#,
    )
    .bind(org_id)
    .bind(run_id)
    .bind(employee_id)
    .bind(&adjustment_kind)
    .bind(&source_period)
    .bind(&reason)
    .bind(delta.delta_base_won)
    .bind(delta.delta_overtime_won)
    .bind(delta.delta_other_taxable_won)
    .bind(delta.delta_nontaxable_won)
    .bind(actor_user_id)
    .bind(withdraws_adjustment_id)
    .bind(source_run_id)
    .bind(&settled_codes)
    .bind(&source_period_end)
    .fetch_one(tx.as_mut())
    .await?;

    let total_gross_delta_won = delta
        .total_gross_delta_won()
        .map_err(|err| LifecycleError::Validation(err.message))?;

    // Someone with no active line is in no calculation, so withdrawing theirs changes none.
    if active_line && status == "CALCULATED" {
        invalidate_calculated_run_for_retro_in_tx(tx, run_id, employee_id).await?;
    } else if active_line && status == "ATTENDANCE_CLOSED" {
        invalidate_stale_line_for_retro_in_tx(tx, run_id, employee_id).await?;
    }

    Ok(RetroAdjustmentRow {
        id: row.try_get("id")?,
        run_id,
        employee_id,
        adjustment_kind,
        employee_display_name,
        employee_number,
        source_period,
        source_period_end,
        reason,
        delta_base_won: delta.delta_base_won,
        delta_overtime_won: delta.delta_overtime_won,
        delta_other_taxable_won: delta.delta_other_taxable_won,
        delta_nontaxable_won: delta.delta_nontaxable_won,
        total_gross_delta_won,
        source_run_id,
        withdraws_adjustment_id,
        withdrawn: false,
        created_by: actor_user_id,
        created_at: row.try_get("created_at")?,
    })
}
