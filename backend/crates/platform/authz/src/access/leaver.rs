// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whether somebody still works here, asked in one place by everything that ends a login with the job.

use console_kernel_core::{KernelError, OrgId, Timestamp};
use sqlx::{Postgres, Transaction};
use time::{Date, UtcOffset};
use uuid::Uuid;

fn db(err: sqlx::Error) -> KernelError {
    KernelError::internal(format!(
        "the end of the employment could not be handled: {err}"
    ))
}

/// The day in Korea, where the last working day ends.
#[must_use]
pub fn work_day(at: Timestamp) -> Date {
    at.to_offset(UtcOffset::from_hms(9, 0, 0).unwrap_or(UtcOffset::UTC))
        .date()
}

/// The last working day is over in every job here: one person has one login, however many jobs.
///
/// # Errors
/// A query failure.
pub async fn has_left_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    today: Date,
) -> Result<bool, KernelError> {
    let left: Option<bool> = sqlx::query_scalar("SELECT person_last_day($1, $2) < $3")
        .bind(org)
        .bind(employee)
        .bind(today)
        .fetch_one(tx.as_mut())
        .await
        .map_err(db)?;
    Ok(left == Some(true))
}

/// Somebody who clocked in on the last day and has not clocked out works the last night. A clock nobody
/// stopped holds the login for twelve hours after midnight at the most.
///
/// # Errors
/// A query failure.
pub async fn last_shift_open_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
) -> Result<bool, KernelError> {
    let open: Option<bool> = sqlx::query_scalar(
        "SELECT last.state_after <> 'OFF_DUTY' AND last.work_date >= e.exit_on
                AND clock_timestamp() < (e.exit_on + 1)::timestamp AT TIME ZONE 'Asia/Seoul' + interval '12 hours'
           FROM employees e CROSS JOIN LATERAL (SELECT r.state_after, r.work_date FROM employee_attendance_records r
                 WHERE r.org_id = e.org_id AND r.employee_id = e.id ORDER BY r.occurred_at DESC, r.id DESC LIMIT 1) last
          WHERE e.org_id = $1 AND e.id = $2 AND e.exit_on IS NOT NULL",
    )
    .bind(org)
    .bind(employee)
    .fetch_optional(tx.as_mut())
    .await
    .map_err(db)?;
    Ok(open == Some(true))
}

/// Whether another holder of the ops account stays. Locks the holders, as naming and releasing one do. Of two who
/// left together one stays the last, or neither could name a third.
///
/// # Errors
/// A query failure.
pub async fn other_holder_stays_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    account: Uuid,
    today: Date,
) -> Result<bool, KernelError> {
    let holders: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM users WHERE org_id = $1 AND is_tenant_ops AND is_active ORDER BY id FOR UPDATE",
    )
    .bind(org)
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;
    let staying: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM users WHERE id = ANY($1) AND id <> $2
            AND (id > $2 OR COALESCE(person_last_day(org_id, employee_id) >= $3, true))",
    )
    .bind(holders)
    .bind(account)
    .bind(today)
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;
    Ok(!staying.is_empty())
}

/// Take the ops account away from `holder` with its recovery codes, and the
/// administrator role too unless the account held that before.
///
/// # Errors
/// A query failure; the caller rolls back.
pub async fn end_holding_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    holder: Uuid,
    remove_role: bool,
    reason: &str,
    now: Timestamp,
) -> Result<(), KernelError> {
    sqlx::query(
        "UPDATE users SET is_tenant_ops = false,
                roles = CASE WHEN $3 THEN array_remove(roles, 'SUPER_ADMIN') ELSE roles END
          WHERE org_id = $1 AND id = $2",
    )
    .bind(org.as_uuid())
    .bind(holder)
    .bind(remove_role)
    .execute(tx.as_mut())
    .await
    .map_err(db)?;
    sqlx::query(
        "UPDATE ops_account_holders SET released_at = $3, release_reason = $4
          WHERE org_id = $1 AND user_id = $2 AND released_at IS NULL",
    )
    .bind(org.as_uuid())
    .bind(holder)
    .bind(now)
    .bind(reason)
    .execute(tx.as_mut())
    .await
    .map_err(db)?;
    sqlx::query(
        "UPDATE recovery_codes SET revoked_at = $3, revoked_reason = 'holder_released'
          WHERE org_id = $1 AND user_id = $2 AND consumed_at IS NULL AND revoked_at IS NULL",
    )
    .bind(org.as_uuid())
    .bind(holder)
    .bind(now)
    .execute(tx.as_mut())
    .await
    .map_err(db)?;
    Ok(())
}

/// The last holder of the ops account, whose exit is confirmed.
pub struct LeavingHolder {
    pub account: Uuid,
    pub name: String,
    pub last_day: Option<Date>,
}

/// Who has to name the next holder before the last working day: nobody while another holder stays.
///
/// # Errors
/// A query failure.
pub async fn leaving_last_holder_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
) -> Result<Option<LeavingHolder>, KernelError> {
    let holders: Vec<(Uuid, String, Option<Date>)> = sqlx::query_as(
        "SELECT id, display_name, person_last_day(org_id, employee_id) FROM users
          WHERE org_id = $1 AND is_tenant_ops AND is_active ORDER BY id",
    )
    .bind(org)
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;
    if holders.iter().any(|(_, _, last_day)| last_day.is_none()) {
        return Ok(None);
    }
    Ok(holders
        .into_iter()
        .last()
        .map(|(account, name, last_day)| LeavingHolder {
            account,
            name,
            // An exit recorded without a date.
            last_day: last_day.filter(|day| day.year() > 1),
        }))
}
