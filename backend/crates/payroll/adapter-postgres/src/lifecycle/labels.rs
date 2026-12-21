// SPDX-License-Identifier: LicenseRef-Proprietary
//! The unit and title a run's payslips will print, as its current calculations stored them.
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::super::LifecycleError;

/// Each current line calculation's stored labels, with the date and unit revision they were
/// resolved for, in line order. A calculation an earlier release wrote has none: its payslip
/// reads the labels at issue.
pub async fn calculation_labels_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Value, LifecycleError> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(jsonb_agg(jsonb_build_array(c.line_id, p.labels_as_of, p.org_unit_label, \
                p.org_unit_revision, p.position_label) ORDER BY c.line_id), '[]'::jsonb) \
         FROM payroll_current_line_calculations c \
         JOIN payroll_line_calculations p ON p.id = c.id WHERE c.run_id = $1",
    )
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?)
}
