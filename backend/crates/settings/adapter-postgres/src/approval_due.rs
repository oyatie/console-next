// SPDX-License-Identifier: LicenseRef-Proprietary
//! Holiday-aware KST business-day due-date lookup inside an armed transaction.

use crate::read::db_error;
use console_kernel_core::{KernelError, OrgId};
use console_settings_domain::approval_policy::{
    ApprovalDocClass, ApprovalDueMode, compute_step_due_date,
};
use sqlx::{PgConnection, Row};
use std::collections::HashSet;
use time::{Date, Duration};
use uuid::Uuid;

/// Computes the KST due date for `doc_class` and `step_order` inside an armed
/// transaction, loading Korean public holidays from `attendance_public_holidays`.
pub async fn compute_due_at_in_tx(
    conn: &mut PgConnection,
    org: OrgId,
    doc_class: ApprovalDocClass,
    step_order: i32,
    start_date: Date,
    legal_deadline: Option<Date>,
) -> Result<Date, KernelError> {
    let default = doc_class.default_policy();
    let policy_row = sqlx::query(
        "SELECT id, due_mode, default_step_business_days
           FROM approval_policies
          WHERE org_id = $1 AND doc_class = $2 AND active = true
          ORDER BY version DESC
          LIMIT 1",
    )
    .bind(org.as_uuid())
    .bind(doc_class.as_str())
    .fetch_optional(&mut *conn)
    .await
    .map_err(db_error)?;

    let (due_mode, business_days) = if let Some(row) = policy_row {
        let policy_id: Uuid = row.try_get("id").map_err(db_error)?;
        let mode_raw: String = row.try_get("due_mode").map_err(db_error)?;
        let default_days: i32 = row
            .try_get("default_step_business_days")
            .map_err(db_error)?;
        let step_override: Option<i32> = sqlx::query_scalar(
            "SELECT business_days_override
               FROM approval_policy_steps
              WHERE org_id = $1 AND policy_id = $2 AND step_order = $3",
        )
        .bind(org.as_uuid())
        .bind(policy_id)
        .bind(step_order)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?
        .flatten();
        (
            mode_raw.parse::<ApprovalDueMode>()?,
            step_override.unwrap_or(default_days),
        )
    } else {
        (default.due_mode, default.default_step_business_days)
    };

    let upper = start_date.saturating_add(Duration::days(120));
    let holiday_rows: Vec<Date> = sqlx::query_scalar(
        "SELECT holiday_date
           FROM attendance_public_holidays
          WHERE holiday_date >= $1 AND holiday_date <= $2",
    )
    .bind(start_date)
    .bind(upper)
    .fetch_all(&mut *conn)
    .await
    .map_err(db_error)?;
    let holidays: HashSet<Date> = holiday_rows.into_iter().collect();
    let days = u32::try_from(business_days.max(0)).unwrap_or(3);
    Ok(compute_step_due_date(
        start_date,
        days,
        &holidays,
        legal_deadline,
        due_mode,
    ))
}
