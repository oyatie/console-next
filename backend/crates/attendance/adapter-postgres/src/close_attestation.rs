// SPDX-License-Identifier: LicenseRef-Proprietary
//! State-digest-bound second-person attestation persistence, verification,
//! atomic consumption, and org-wide period-lock coordination for month closes.

use std::collections::BTreeSet;

use console_attendance_application::{self as app, CallerScope, CloseAttestationRead};
use console_attendance_domain::AttendanceDateRange;
use console_kernel_core::OrgId;
use console_platform_db::with_audits;
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::close_guard::{digest, holders};
use crate::keys::event;
use crate::{AttendanceStoreError, PgAttendanceStore, close_checks, close_month_lock, month_after};

pub(crate) async fn latest_valid_attestation_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    month: Date,
    branch_scope: Option<Uuid>,
    state_digest: &str,
    other_holders: &BTreeSet<Uuid>,
) -> Result<Option<CloseAttestationRead>, AttendanceStoreError> {
    if other_holders.is_empty() {
        return Ok(None);
    }
    let rows = sqlx::query(
        "SELECT id, month, branch_id, attested_by, state_digest, attested_at, expires_at
         FROM attendance_close_attestations
         WHERE month = $1
           AND branch_id IS NOT DISTINCT FROM $2
           AND state_digest = $3
           AND consumed_at IS NULL
           AND expires_at > clock_timestamp()
         ORDER BY attested_at DESC, id DESC",
    )
    .bind(month)
    .bind(branch_scope)
    .bind(state_digest)
    .fetch_all(tx.as_mut())
    .await?;
    for row in rows {
        let attested_by: Uuid = row.try_get("attested_by")?;
        if other_holders.contains(&attested_by) {
            return Ok(Some(CloseAttestationRead {
                id: row.try_get("id")?,
                month: row.try_get("month")?,
                branch_id: row.try_get("branch_id")?,
                attested_by,
                state_digest: row.try_get("state_digest")?,
                attested_at: row.try_get("attested_at")?,
                expires_at: row.try_get("expires_at")?,
            }));
        }
    }
    Ok(None)
}

pub(crate) async fn verify_second_attestation_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    actor_user_id: Uuid,
    month: Date,
    branch_scope: Option<Uuid>,
    current_state_digest: &str,
    attestation_id: Uuid,
) -> Result<(Uuid, Uuid), AttendanceStoreError> {
    let Some(row) = sqlx::query(
        "SELECT id, month, branch_id, attested_by, state_digest, consumed_at,
                (expires_at > clock_timestamp()) AS unexpired
         FROM attendance_close_attestations
         WHERE id = $1
         FOR UPDATE",
    )
    .bind(attestation_id)
    .fetch_optional(tx.as_mut())
    .await?
    else {
        return Err(AttendanceStoreError::SecondPersonRequired);
    };
    let row_month: Date = row.try_get("month")?;
    let row_branch: Option<Uuid> = row.try_get("branch_id")?;
    let attested_by: Uuid = row.try_get("attested_by")?;
    let row_digest: String = row.try_get("state_digest")?;
    let consumed_at: Option<OffsetDateTime> = row.try_get("consumed_at")?;
    let unexpired: bool = row.try_get("unexpired")?;
    if row_month != month
        || row_branch != branch_scope
        || consumed_at.is_some()
        || !unexpired
        || row_digest != current_state_digest
        || attested_by == actor_user_id
    {
        return Err(AttendanceStoreError::SecondPersonRequired);
    }
    if holders::is_same_human_in_tx(tx, org_id, actor_user_id, attested_by).await? {
        return Err(AttendanceStoreError::SecondPersonRequired);
    }
    if !holders::user_holds_close_authority_in_tx(tx, org_id, attested_by, branch_scope, true)
        .await?
    {
        return Err(AttendanceStoreError::SecondPersonRequired);
    }
    Ok((row.try_get("id")?, attested_by))
}

pub(crate) async fn consume_attestation_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    attestation_id: Uuid,
    consumed_by: Uuid,
    close_id: Uuid,
) -> Result<(), AttendanceStoreError> {
    let result = sqlx::query(
        "UPDATE attendance_close_attestations
         SET consumed_at = clock_timestamp(),
             consumed_by = $2,
             consumed_close_id = $3
         WHERE id = $1 AND consumed_at IS NULL",
    )
    .bind(attestation_id)
    .bind(consumed_by)
    .bind(close_id)
    .execute(tx.as_mut())
    .await?;
    if result.rows_affected() != 1 {
        return Err(AttendanceStoreError::SecondPersonRequired);
    }
    Ok(())
}

pub(crate) async fn ensure_org_period_lock(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    close_month: &str,
    month: Date,
    last: Date,
) -> Result<(Option<Uuid>, bool), AttendanceStoreError> {
    console_platform_db::lock_period_lock_key(
        tx,
        console_platform_db::PeriodLockDomain::Payroll,
        caller.org_id,
    )
    .await?;
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM period_locks WHERE domain='payroll' AND pay_group_id IS NULL \
         AND unlocked_at IS NULL AND period_start = $1 AND period_end = $2 \
         ORDER BY locked_at DESC LIMIT 1",
    )
    .bind(month)
    .bind(last)
    .fetch_optional(tx.as_mut())
    .await?;
    match existing {
        Some(id) => Ok((Some(id), false)),
        None => {
            let overlaps: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM period_locks WHERE domain='payroll' \
                 AND period_lock_effective(period_locks) \
                 AND period_start <= $2 AND period_end >= $1",
            )
            .bind(month)
            .bind(last)
            .fetch_one(tx.as_mut())
            .await?;
            if overlaps != 0 {
                return Err(AttendanceStoreError::Conflict);
            }
            let id = sqlx::query_scalar(
                "INSERT INTO period_locks \
                 (org_id,domain,period_start,period_end,reason,locked_by) \
                 VALUES ($1,'payroll',$2,$3,$4,$5) RETURNING id",
            )
            .bind(caller.org_id)
            .bind(month)
            .bind(last)
            .bind(format!("attendance close {close_month}"))
            .bind(caller.user_id)
            .fetch_one(tx.as_mut())
            .await?;
            Ok((Some(id), true))
        }
    }
}

impl PgAttendanceStore {
    pub async fn attest_close(
        &self,
        caller: &CallerScope,
        month_raw: &str,
        branch_scope: Option<Uuid>,
    ) -> Result<CloseAttestationRead, AttendanceStoreError> {
        app::ensure_scope(caller, branch_scope)?;
        let month = AttendanceDateRange::selected_month_with_buffer(month_raw)
            .map_err(app::AttendanceApplicationError::from)?
            .from;
        let next = month_after(month)?;
        let org = OrgId::from_uuid(caller.org_id);
        let caller = caller.clone();
        let ym = digest::month_ym(month);
        let id = Uuid::new_v4();
        with_audits::<_, _, AttendanceStoreError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                close_month_lock(tx, caller.org_id, month).await?;
                let checks = close_checks(tx, month, branch_scope).await?;
                if !checks.ready() {
                    return Err(AttendanceStoreError::CloseBlocked);
                }
                if !holders::user_holds_close_authority_in_tx(
                    tx,
                    caller.org_id,
                    caller.user_id,
                    branch_scope,
                    true,
                )
                .await?
                {
                    return Err(AttendanceStoreError::Application(
                        app::AttendanceApplicationError::ForbiddenBranch,
                    ));
                }
                let state_digest =
                    digest::compute_close_state_digest(tx, month, next, branch_scope).await?;
                let (attested_at, expires_at): (OffsetDateTime, OffsetDateTime) = sqlx::query_as(
                    "WITH now_ts AS (SELECT clock_timestamp() AS ts)
                     INSERT INTO attendance_close_attestations
                         (id, org_id, month, branch_id, attested_by, state_digest,
                          attested_at, expires_at)
                     SELECT $1, $2, $3, $4, $5, $6, now_ts.ts, now_ts.ts + interval '24 hours'
                     FROM now_ts
                     RETURNING attested_at, expires_at",
                )
                .bind(id)
                .bind(caller.org_id)
                .bind(month)
                .bind(branch_scope)
                .bind(caller.user_id)
                .bind(&state_digest)
                .fetch_one(tx.as_mut())
                .await?;
                let audit = event(
                    &caller,
                    "attendance.close.attest",
                    "attendance_close_attestation",
                    id,
                    branch_scope,
                    Some(json!({
                        "month": ym,
                        "stateDigest": state_digest,
                        "expiresAt": expires_at.unix_timestamp(),
                    })),
                )?;
                Ok((
                    CloseAttestationRead {
                        id,
                        month,
                        branch_id: branch_scope,
                        attested_by: caller.user_id,
                        state_digest,
                        attested_at,
                        expires_at,
                    },
                    vec![audit],
                ))
            })
        })
        .await
    }
}
