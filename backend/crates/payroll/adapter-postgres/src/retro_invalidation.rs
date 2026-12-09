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
