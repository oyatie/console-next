// SPDX-License-Identifier: LicenseRef-Proprietary
//! The login of somebody whose last working day is over, closed by the daily run. HR's confirmation closes it only
//! when that day has already passed; an exit confirmed ahead leaves the login open for the days still worked.

use console_kernel_core::{AuditSource, OrgId};
use console_platform_authz::access::{
    end_former_login, has_left_tx, last_shift_open_tx, only_hands_over_tx, other_holder_stays_tx,
    revoke_privileged_access,
};
use console_platform_db::settings_read::resolve_in_tx;
use console_platform_db::{with_audits, with_org_conn};
use console_settings_domain::{SettingKey, SettingValue};
use sqlx::{Postgres, Transaction};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::store::load_employee_for_lifecycle;
use crate::cases::observe;
use crate::{HrError, HrService};

/// Once an exit: a login somebody opened again afterwards stays open. The last holder of the ops account had the
/// sessions ended and keeps the login until another holder is there, perhaps before the last day.
const STILL_OPEN: &str = "SELECT e.id, u.id, u.is_tenant_ops, EXISTS (SELECT 1 FROM audit_events a \
            WHERE a.org_id = u.org_id AND a.target_type = 'user' AND a.target_id = u.id::text \
              AND a.action = 'user.access.end_on_exit' \
              AND a.occurred_at >= (person_last_day(u.org_id, u.employee_id) + 1)::timestamp AT TIME ZONE 'Asia/Seoul') \
     FROM users u JOIN employees e ON e.org_id = u.org_id AND e.id = u.employee_id \
     WHERE u.org_id = $1 AND ($3::uuid IS NULL OR e.id = $3) AND u.is_active \
       AND (u.is_tenant_ops OR e.employment_status = 'EXITED' AND (e.exit_on IS NULL OR e.exit_on < $2)) \
     ORDER BY e.id";

/// Until when somebody who has left may open their own pay slips and certificates: the days the company sets, counted
/// from the end of the last working day. Without a readable setting there are none.
pub(crate) async fn papers_until(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    employee: Uuid,
    now: OffsetDateTime,
) -> Result<Option<OffsetDateTime>, HrError> {
    let key = SettingKey::ExitAccessSelfServiceDays;
    let resolved = resolve_in_tx(tx.as_mut(), org, &[key], None, now)
        .await
        .map_err(HrError::from_kernel)?;
    let Some(SettingValue::Int(days)) = resolved
        .get(&key)
        .and_then(|found| found.as_ref().ok())
        .map(|found| found.value.clone())
    else {
        return Ok(None);
    };
    let last_day: Option<Date> = sqlx::query_scalar("SELECT person_last_day($1, $2)")
        .bind(org.as_uuid())
        .bind(employee)
        .fetch_one(tx.as_mut())
        .await?;
    Ok(last_day.and_then(|day| {
        day.midnight()
            .assume_offset(time::macros::offset!(+9))
            .checked_add(Duration::days(days.saturating_add(1)))
    }))
}

/// Exits whose step "access ended" waits though the person has left and has no open login any more: closed by hand, or
/// taken off the record.
const NOTHING_LEFT_OPEN: &str = "SELECT c.employee_id, c.id FROM lifecycle_cases c \
     JOIN lifecycle_case_items i ON i.org_id = c.org_id AND i.case_id = c.id \
     WHERE c.org_id = $1 AND c.kind = 'EXIT' AND c.state <> 'CANCELLED' AND i.item_key = 'X16' \
       AND i.status IN ('OPEN', 'PENDING_TRIGGER', 'BLOCKED') AND person_last_day(c.org_id, c.employee_id) < $2 \
       AND NOT EXISTS (SELECT 1 FROM person_jobs(c.org_id, c.employee_id) mine \
             JOIN users u ON u.org_id = c.org_id AND u.employee_id = mine.job AND u.is_active) \
     ORDER BY c.id FOR UPDATE OF i SKIP LOCKED";

/// Whose login the run ends now.
async fn due(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    today: Date,
    employee: Option<Uuid>,
) -> Result<Vec<Uuid>, HrError> {
    let open: Vec<(Uuid, Uuid, bool, bool)> = sqlx::query_as(STILL_OPEN)
        .bind(org)
        .bind(today)
        .bind(employee)
        .fetch_all(tx.as_mut())
        .await?;
    let mut due = Vec::new();
    for (employee, account, holder, ended_once) in open {
        let handed_over = holder
            && only_hands_over_tx(tx, org, account, today)
                .await
                .map_err(HrError::from_kernel)?
            && other_holder_stays_tx(tx, org, account, today)
                .await
                .map_err(HrError::from_kernel)?;
        if handed_over
            || !ended_once
                && has_left_tx(tx, org, employee, today)
                    .await
                    .map_err(HrError::from_kernel)?
                && !last_shift_open_tx(tx, org, employee)
                    .await
                    .map_err(HrError::from_kernel)?
        {
            due.push(employee);
        }
    }
    Ok(due)
}

impl HrService {
    /// Each login closes in its own audited transaction; a fault is logged and the next run tries again.
    pub(super) async fn close_leaver_logins(&self, org: OrgId, today: Date) {
        let open = match with_org_conn::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move { due(tx, *org.as_uuid(), today, None).await })
        })
        .await
        {
            Ok(open) => open,
            Err(error) => {
                tracing::warn!(org = %org, error = %error.message, "logins of people who left could not be listed; retrying next run");
                return;
            }
        };
        for employee in open {
            let closed = with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
                Box::pin(async move {
                    // The person first, as every writer does; then the list is asked again, for another run may have been here.
                    load_employee_for_lifecycle(tx, *org.as_uuid(), employee).await?;
                    if due(tx, *org.as_uuid(), today, Some(employee))
                        .await?
                        .is_empty()
                    {
                        return Ok((false, Vec::new()));
                    }
                    let now = OffsetDateTime::now_utc();
                    let papers = papers_until(tx, org, employee, now).await?;
                    let (done, events) =
                        revoke_privileged_access(tx, org, employee, now, papers, None, now)
                            .await
                            .map_err(HrError::from_kernel)?;
                    if let Some(event) = events.last().filter(|_| done.over) {
                        observe::access_ended(tx, *org.as_uuid(), employee, *event.id.as_uuid())
                            .await?;
                    }
                    let events = events
                        .into_iter()
                        .map(|event| event.with_source(AuditSource::Scheduler))
                        .collect();
                    Ok((true, events))
                })
            })
            .await;
            match closed {
                Ok(true) => tracing::info!(org = %org, "login of a person who left closed"),
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(org = %org, error = %error.message, "login of a person who left could not be closed; retrying next run")
                }
            }
        }
        let settled = with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let exits: Vec<(Uuid, Uuid)> = sqlx::query_as(NOTHING_LEFT_OPEN)
                    .bind(org.as_uuid())
                    .bind(today)
                    .fetch_all(tx.as_mut())
                    .await?;
                let mut events = Vec::new();
                for (employee, case) in exits {
                    let seen = observe::access_checked(org, None, case)?
                        .with_source(AuditSource::Scheduler);
                    observe::access_ended(tx, *org.as_uuid(), employee, *seen.id.as_uuid()).await?;
                    events.push(seen);
                }
                Ok(((), events))
            })
        })
        .await;
        if let Err(error) = settled {
            tracing::warn!(org = %org, error = %error.message, "ended access could not be written into the exits; retrying next run");
        }
    }

    /// Where the time for the own papers is over, the passkeys go too. The sign-in already refuses from that instant.
    pub(super) async fn end_former_logins(&self, org: OrgId) {
        let over = with_org_conn::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                Ok(sqlx::query_scalar::<_, Uuid>(
                    "SELECT id FROM users WHERE org_id = $1 AND NOT is_active AND former_until <= now() ORDER BY id",
                )
                .bind(org.as_uuid())
                .fetch_all(tx.as_mut())
                .await?)
            })
        })
        .await;
        let over = match over {
            Ok(over) => over,
            Err(error) => {
                tracing::warn!(org = %org, error = %error.message, "ended logins of people who left could not be listed; retrying next run");
                return;
            }
        };
        for account in over {
            let ended = with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
                Box::pin(async move {
                    let events = end_former_login(tx, org, account, OffsetDateTime::now_utc())
                        .await
                        .map_err(HrError::from_kernel)?;
                    let events = events
                        .into_iter()
                        .map(|event| event.with_source(AuditSource::Scheduler))
                        .collect();
                    Ok(((), events))
                })
            })
            .await;
            if let Err(error) = ended {
                tracing::warn!(org = %org, error = %error.message, "ended login of a person who left could not be cleared; retrying next run")
            }
        }
    }
}
