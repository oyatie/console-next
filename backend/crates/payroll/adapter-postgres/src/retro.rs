// SPDX-License-Identifier: LicenseRef-Proprietary
//! Persistence for retroactive pay adjustments (`payroll_retro_adjustments`).

#[path = "retro_invalidation.rs"]
mod invalidation;

use std::collections::HashMap;

use console_payroll_domain::retro::{
    RetroDelta, RetroTotals, aggregate_retro_adjustments, validate_source_period,
};
use invalidation::{
    invalidate_calculated_run_for_retro_in_tx, invalidate_stale_line_for_retro_in_tx,
};
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::lifecycle::LifecycleError;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateRetroAdjustmentInput {
    pub employee_id: Uuid,
    pub source_period: String,
    pub reason: String,
    #[serde(default)]
    pub delta_base_won: i64,
    #[serde(default)]
    pub delta_overtime_won: i64,
    #[serde(default)]
    pub delta_taxable_won: i64,
    #[serde(default)]
    pub delta_nontaxable_won: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RetroAdjustmentRow {
    pub id: Uuid,
    pub run_id: Uuid,
    pub employee_id: Uuid,
    pub employee_display_name: String,
    pub employee_number: Option<String>,
    pub source_period: String,
    pub reason: String,
    pub delta_base_won: i64,
    pub delta_overtime_won: i64,
    pub delta_taxable_won: i64,
    pub delta_nontaxable_won: i64,
    pub total_gross_delta_won: i64,
    pub created_by: Uuid,
    #[serde(with = "console_kernel_core::timestamp")]
    pub created_at: OffsetDateTime,
}

pub async fn list_retro_adjustments_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Vec<RetroAdjustmentRow>, LifecycleError> {
    let exists: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM payroll_draft_runs WHERE id = $1")
            .bind(run_id)
            .fetch_optional(tx.as_mut())
            .await?;
    if exists.is_none() {
        return Err(LifecycleError::NotFound);
    }
    let rows = sqlx::query(
        r#"
        SELECT r.id, r.run_id, r.employee_id,
               COALESCE(l.employee_display_name, console_employee_facts(r.org_id, r.employee_id)->>'legal_name', '') AS employee_display_name,
               e.employee_number,
               r.source_period, r.reason,
               r.delta_base_won, r.delta_overtime_won,
               r.delta_taxable_won, r.delta_nontaxable_won,
               r.created_by, r.created_at
        FROM payroll_retro_adjustments r
        LEFT JOIN employees e ON e.org_id = r.org_id AND e.id = r.employee_id
        LEFT JOIN payroll_draft_lines l
          ON l.org_id = r.org_id AND l.run_id = r.run_id AND l.employee_id = r.employee_id
         AND l.calculation_status <> 'VOID'
        WHERE r.run_id = $1
        ORDER BY r.created_at DESC, r.id DESC
        "#,
    )
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?;

    rows.iter().map(row_to_retro).collect()
}

pub async fn create_retro_adjustment_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
    actor_user_id: Uuid,
    input: CreateRetroAdjustmentInput,
) -> Result<RetroAdjustmentRow, LifecycleError> {
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM payroll_draft_runs WHERE id = $1 FOR UPDATE")
            .bind(run_id)
            .fetch_optional(tx.as_mut())
            .await?;
    let Some(status) = status else {
        return Err(LifecycleError::NotFound);
    };
    if !matches!(
        status.as_str(),
        "STAGED" | "BLOCKED_LEGAL_GATE" | "READY_FOR_REVIEW" | "ATTENDANCE_CLOSED" | "CALCULATED"
    ) {
        return Err(LifecycleError::InvalidState(format!(
            "cannot record retroactive adjustments while run status is {status}"
        )));
    }
    let source_period = validate_source_period(&input.source_period)
        .map_err(|err| LifecycleError::Validation(err.message))?
        .to_owned();
    let reason = input.reason.trim().to_owned();
    if reason.is_empty() || reason.chars().count() > 500 {
        return Err(LifecycleError::Validation(
            "reason must be between 1 and 500 characters".into(),
        ));
    }
    let delta = RetroDelta {
        delta_base_won: input.delta_base_won,
        delta_overtime_won: input.delta_overtime_won,
        delta_taxable_won: input.delta_taxable_won,
        delta_nontaxable_won: input.delta_nontaxable_won,
    }
    .validate()
    .map_err(|err| LifecycleError::Validation(err.message))?;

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
    .bind(input.employee_id)
    .fetch_optional(tx.as_mut())
    .await?;
    let Some((employee_display_name, employee_number)) = member else {
        return Err(LifecycleError::Validation(
            "employee is not an active line in this payroll run".into(),
        ));
    };

    let row = sqlx::query(
        r#"
        INSERT INTO payroll_retro_adjustments (
            org_id, run_id, employee_id, source_period, reason,
            delta_base_won, delta_overtime_won, delta_taxable_won, delta_nontaxable_won,
            created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        RETURNING id, created_at
        "#,
    )
    .bind(org_id)
    .bind(run_id)
    .bind(input.employee_id)
    .bind(&source_period)
    .bind(&reason)
    .bind(delta.delta_base_won)
    .bind(delta.delta_overtime_won)
    .bind(delta.delta_taxable_won)
    .bind(delta.delta_nontaxable_won)
    .bind(actor_user_id)
    .fetch_one(tx.as_mut())
    .await?;

    let total_gross_delta_won = delta
        .total_gross_delta_won()
        .map_err(|err| LifecycleError::Validation(err.message))?;

    if status == "CALCULATED" {
        invalidate_calculated_run_for_retro_in_tx(tx, run_id, input.employee_id).await?;
    } else if status == "ATTENDANCE_CLOSED" {
        invalidate_stale_line_for_retro_in_tx(tx, run_id, input.employee_id).await?;
    }

    Ok(RetroAdjustmentRow {
        id: row.try_get("id")?,
        run_id,
        employee_id: input.employee_id,
        employee_display_name,
        employee_number,
        source_period,
        reason,
        delta_base_won: delta.delta_base_won,
        delta_overtime_won: delta.delta_overtime_won,
        delta_taxable_won: delta.delta_taxable_won,
        delta_nontaxable_won: delta.delta_nontaxable_won,
        total_gross_delta_won,
        created_by: actor_user_id,
        created_at: row.try_get("created_at")?,
    })
}

pub async fn retro_totals_by_employee_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<HashMap<Uuid, RetroTotals>, LifecycleError> {
    let rows = sqlx::query(
        r#"
        SELECT employee_id, delta_base_won, delta_overtime_won,
               delta_taxable_won, delta_nontaxable_won
        FROM payroll_retro_adjustments
        WHERE run_id = $1
        ORDER BY created_at ASC, id ASC
        "#,
    )
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?;

    let mut grouped: HashMap<Uuid, Vec<RetroDelta>> = HashMap::new();
    for row in rows {
        let employee_id: Uuid = row.try_get("employee_id")?;
        grouped.entry(employee_id).or_default().push(RetroDelta {
            delta_base_won: row.try_get("delta_base_won")?,
            delta_overtime_won: row.try_get("delta_overtime_won")?,
            delta_taxable_won: row.try_get("delta_taxable_won")?,
            delta_nontaxable_won: row.try_get("delta_nontaxable_won")?,
        });
    }
    let mut totals = HashMap::with_capacity(grouped.len());
    for (employee_id, items) in grouped {
        let sum = aggregate_retro_adjustments(&items)
            .map_err(|err| LifecycleError::Validation(err.message))?;
        totals.insert(employee_id, sum);
    }
    Ok(totals)
}

fn row_to_retro(row: &sqlx::postgres::PgRow) -> Result<RetroAdjustmentRow, LifecycleError> {
    let delta_base_won: i64 = row.try_get("delta_base_won")?;
    let delta_overtime_won: i64 = row.try_get("delta_overtime_won")?;
    let delta_taxable_won: i64 = row.try_get("delta_taxable_won")?;
    let delta_nontaxable_won: i64 = row.try_get("delta_nontaxable_won")?;
    let delta = RetroDelta {
        delta_base_won,
        delta_overtime_won,
        delta_taxable_won,
        delta_nontaxable_won,
    };
    let total_gross_delta_won = delta
        .total_gross_delta_won()
        .map_err(|err| LifecycleError::Validation(err.message))?;
    Ok(RetroAdjustmentRow {
        id: row.try_get("id")?,
        run_id: row.try_get("run_id")?,
        employee_id: row.try_get("employee_id")?,
        employee_display_name: row.try_get("employee_display_name")?,
        employee_number: row.try_get("employee_number")?,
        source_period: row.try_get("source_period")?,
        reason: row.try_get("reason")?,
        delta_base_won,
        delta_overtime_won,
        delta_taxable_won,
        delta_nontaxable_won,
        total_gross_delta_won,
        created_by: row.try_get("created_by")?,
        created_at: row.try_get("created_at")?,
    })
}
