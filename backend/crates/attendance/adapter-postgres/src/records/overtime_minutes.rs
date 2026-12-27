// SPDX-License-Identifier: LicenseRef-Proprietary
//! The day's approvals of typed overtime, as the overtime register lists them.

use console_attendance_application::overtime::MinutesApprovalRead;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use crate::schedule::ScheduleStoreError as Error;

/// The day's approvals of typed overtime and their cancellations, most recent first.
pub(super) async fn minutes_approvals(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    date: Date,
) -> Result<Vec<MinutesApprovalRead>, Error> {
    let rows = sqlx::query_as::<_, (Uuid, Uuid, i32, Option<Uuid>, String, time::OffsetDateTime, Option<Uuid>, bool)>(
        "SELECT a.id, a.entry_id, a.minutes, a.approver_employee_id, a.reason, a.recorded_at, a.cancels_id,
                EXISTS(SELECT 1 FROM attendance_declared_overtime_approvals c WHERE c.org_id = a.org_id AND c.cancels_id = a.id)
         FROM attendance_declared_overtime_approvals a
         WHERE a.org_id = $1 AND a.employee_id = $2 AND a.work_date = $3
         ORDER BY a.recorded_at DESC, a.id DESC",
    )
    .bind(org)
    .bind(employee)
    .bind(date)
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                id,
                entry_id,
                minutes,
                approver_employee_id,
                reason,
                recorded_at,
                cancels_id,
                cancelled,
            )| {
                MinutesApprovalRead {
                    id,
                    entry_id,
                    minutes,
                    approver_employee_id,
                    reason,
                    recorded_at,
                    cancels_id,
                    cancelled,
                }
            },
        )
        .collect())
}
