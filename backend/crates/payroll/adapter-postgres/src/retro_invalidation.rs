// SPDX-License-Identifier: LicenseRef-Proprietary
//! Atomic invalidation helpers when retroactive pay adjustments mutate a
//! calculated payroll run.

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::lifecycle::LifecycleError;

pub(super) async fn invalidate_calculated_run_for_retro_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<(), LifecycleError> {
    sqlx::query(
        "UPDATE payroll_draft_runs SET status = 'ATTENDANCE_CLOSED', updated_at = now() WHERE id = $1",
    )
    .bind(run_id)
    .execute(tx.as_mut())
    .await?;
    sqlx::query(
        r#"
        UPDATE payroll_draft_lines
        SET calculation_status = 'BLOCKED_LEGAL_GATE',
            blockers = '["RETRO_ADJUSTMENT_RECALCULATION_REQUIRED"]'::jsonb,
            updated_at = now()
        WHERE run_id = $1
          AND employee_id = $2
          AND calculation_status <> 'VOID'
        "#,
    )
    .bind(run_id)
    .bind(employee_id)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

pub(super) async fn invalidate_stale_line_for_retro_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<(), LifecycleError> {
    sqlx::query(
        r#"
        UPDATE payroll_draft_lines l
        SET calculation_status = 'BLOCKED_LEGAL_GATE',
            blockers = '["RETRO_ADJUSTMENT_RECALCULATION_REQUIRED"]'::jsonb,
            updated_at = now()
        WHERE l.run_id = $1
          AND l.employee_id = $2
          AND l.calculation_status <> 'VOID'
          AND EXISTS (
              SELECT 1
              FROM payroll_current_line_calculations c
              WHERE c.org_id = l.org_id
                AND c.run_id = l.run_id
                AND c.line_id = l.id
          )
        "#,
    )
    .bind(run_id)
    .bind(employee_id)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

pub(super) fn row_to_retro(
    row: &sqlx::postgres::PgRow,
) -> Result<super::RetroAdjustmentRow, LifecycleError> {
    use console_payroll_domain::retro::RetroDelta;
    use sqlx::Row;

    let delta_base_won: i64 = row.try_get("delta_base_won")?;
    let delta_overtime_won: i64 = row.try_get("delta_overtime_won")?;
    let delta_other_taxable_won: i64 = row.try_get("delta_other_taxable_won")?;
    let delta_nontaxable_won: i64 = row.try_get("delta_nontaxable_won")?;
    let delta = RetroDelta {
        delta_base_won,
        delta_overtime_won,
        delta_other_taxable_won,
        delta_nontaxable_won,
    };
    let total_gross_delta_won = delta
        .total_gross_delta_won()
        .map_err(|err| LifecycleError::Validation(err.message))?;
    Ok(super::RetroAdjustmentRow {
        id: row.try_get("id")?,
        run_id: row.try_get("run_id")?,
        employee_id: row.try_get("employee_id")?,
        adjustment_kind: row.try_get("adjustment_kind")?,
        employee_display_name: row.try_get("employee_display_name")?,
        employee_number: row.try_get("employee_number")?,
        source_period: row.try_get("source_period")?,
        source_period_end: row.try_get("source_period_end")?,
        reason: row.try_get("reason")?,
        delta_base_won,
        delta_overtime_won,
        delta_other_taxable_won,
        delta_nontaxable_won,
        total_gross_delta_won,
        source_run_id: row.try_get("source_run_id")?,
        withdraws_adjustment_id: row.try_get("withdraws_adjustment_id")?,
        withdrawn: row.try_get("withdrawn")?,
        created_by: row.try_get("created_by")?,
        created_at: row.try_get("created_at")?,
    })
}
