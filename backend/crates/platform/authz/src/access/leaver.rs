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

/// Another job of the same person here on `today`: one person has one login, however many jobs.
///
/// # Errors
/// A query failure.
pub async fn other_job_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    today: Date,
) -> Result<bool, KernelError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM employee_person_bindings own
           JOIN employee_person_bindings other ON other.org_id = own.org_id
            AND other.person_id = own.person_id AND other.employee_id <> own.employee_id
           JOIN employees job ON job.org_id = other.org_id AND job.id = other.employee_id
          WHERE own.org_id = $1 AND own.employee_id = $2 AND job.merged_into_employee_id IS NULL
            AND job.employment_status <> 'VOIDED'
            AND (job.employment_status <> 'EXITED' OR job.exit_on >= $3))",
    )
    .bind(org)
    .bind(employee)
    .bind(today)
    .fetch_one(tx.as_mut())
    .await
    .map_err(db)
}

/// The last working day is over and no other job goes on.
///
/// # Errors
/// A query failure.
pub async fn has_left_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    today: Date,
) -> Result<bool, KernelError> {
    let over: Option<bool> = sqlx::query_scalar(
        "SELECT employment_status = 'EXITED' AND (exit_on IS NULL OR exit_on < $3)
           FROM employees WHERE org_id = $1 AND id = $2",
    )
    .bind(org)
    .bind(employee)
    .bind(today)
    .fetch_optional(tx.as_mut())
    .await
    .map_err(db)?;
    Ok(over == Some(true) && !other_job_tx(tx, org, employee, today).await?)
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
    let holders: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, employee_id FROM users WHERE org_id = $1 AND is_tenant_ops AND is_active ORDER BY id FOR UPDATE",
    )
    .bind(org)
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;
    for (holder, employee) in holders {
        if holder == account {
            continue;
        }
        let left = match employee {
            Some(employee) => has_left_tx(tx, org, employee, today).await?,
            None => false,
        };
        if !left || holder > account {
            return Ok(true);
        }
    }
    Ok(false)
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
    today: Date,
) -> Result<Option<LeavingHolder>, KernelError> {
    let holders: Vec<(Uuid, Option<Uuid>, String, Option<Date>)> = sqlx::query_as(
        "SELECT u.id, u.employee_id, u.display_name, e.exit_on FROM users u
           LEFT JOIN employees e ON e.org_id = u.org_id AND e.id = u.employee_id
          WHERE u.org_id = $1 AND u.is_tenant_ops AND u.is_active ORDER BY u.id",
    )
    .bind(org)
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;
    let mut last = None;
    for (account, employee, name, last_day) in holders {
        let after = last_day
            .and_then(Date::next_day)
            .unwrap_or(today)
            .max(today);
        let leaves = match employee {
            Some(employee) => has_left_tx(tx, org, employee, after).await?,
            None => false,
        };
        if !leaves {
            return Ok(None);
        }
        last = Some(LeavingHolder {
            account,
            name,
            last_day,
        });
    }
    Ok(last)
}
