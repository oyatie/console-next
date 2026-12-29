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

/// Somebody who clocked in on the last day, in whichever job, and has not clocked out works the last night. A clock
/// nobody stopped holds the login for twelve hours after midnight at the most.
///
/// # Errors
/// A query failure.
pub async fn last_shift_open_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
) -> Result<bool, KernelError> {
    let open: Option<bool> = sqlx::query_scalar(
        "SELECT bool_or(last.state_after <> 'OFF_DUTY' AND last.work_date >= ends.day)
                AND clock_timestamp() < (min(ends.day) + 1)::timestamp AT TIME ZONE 'Asia/Seoul' + interval '12 hours'
           FROM (SELECT person_last_day($1, $2) AS day) ends CROSS JOIN person_jobs($1, $2) mine
           CROSS JOIN LATERAL (SELECT r.state_after, r.work_date FROM employee_attendance_records r
                 WHERE r.org_id = $1 AND r.employee_id = mine.job ORDER BY r.occurred_at DESC, r.id DESC LIMIT 1) last",
    )
    .bind(org)
    .bind(employee)
    .fetch_one(tx.as_mut())
    .await
    .map_err(db)?;
    Ok(open == Some(true))
}

/// Whether the exit has ended the access of the last holder of the ops account: after the last day and its night, or
/// already at the confirmation. Until somebody else holds it, that login names the next holder and nothing else.
///
/// # Errors
/// A query failure.
pub async fn only_hands_over_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    account: Uuid,
    today: Date,
) -> Result<bool, KernelError> {
    let leaving: Option<(Uuid, Date)> = sqlx::query_as(
        "SELECT employee_id, last_day FROM (SELECT employee_id, person_last_day(org_id, employee_id) AS last_day
           FROM users WHERE org_id = $1 AND id = $2 AND is_tenant_ops) holder WHERE last_day IS NOT NULL",
    )
    .bind(org)
    .bind(account)
    .fetch_optional(tx.as_mut())
    .await
    .map_err(db)?;
    let Some((employee, last_day)) = leaving else {
        return Ok(false);
    };
    if last_day < today && !last_shift_open_tx(tx, org, employee).await? {
        return Ok(true);
    }
    // The newest receipt speaks: an exit taken back and confirmed anew may let the last days be worked.
    let at_confirmation: Option<bool> = sqlx::query_scalar(
        "SELECT (after_snap ->> 'only_hands_over')::boolean FROM audit_events
          WHERE org_id = $1 AND target_type = 'user' AND target_id = $2::text AND action = 'user.access.end_on_exit'
          ORDER BY occurred_at DESC, id DESC LIMIT 1",
    )
    .bind(org)
    .bind(account)
    .fetch_optional(tx.as_mut())
    .await
    .map_err(db)?
    .flatten();
    Ok(at_confirmation == Some(true))
}

/// Whether another holder of the ops account stays. Locks the holders, as naming and releasing one do. Of two who
/// have left the one who left later stays the last, or neither could name a third.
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
        "WITH ends AS (SELECT id, person_last_day(org_id, employee_id) AS day FROM users WHERE id = ANY($1))
         SELECT other.id FROM ends other JOIN ends own ON own.id = $2 AND other.id <> own.id
          WHERE COALESCE(other.day >= $3, true) OR (other.day, other.id) > (own.day, own.id)",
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
        "SELECT id, display_name, person_last_day(org_id, employee_id) AS last_day FROM person_accounts_current
          WHERE org_id = $1 AND is_tenant_ops AND is_active ORDER BY last_day, id",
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
