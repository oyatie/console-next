// SPDX-License-Identifier: LicenseRef-Proprietary
//! The login of somebody whose last working day is over, closed by the daily run. HR's confirmation closes it only
//! when that day has already passed; an exit confirmed ahead leaves the login open for the days still worked.

use console_kernel_core::{AuditSource, OrgId};
use console_platform_authz::access::{end_former_login, revoke_privileged_access};
use console_platform_db::settings_read::resolve_in_tx;
use console_platform_db::{with_audits, with_org_conn};
use console_settings_domain::{SettingKey, SettingValue};
use sqlx::{Postgres, Transaction};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::store::load_employee_for_lifecycle;
use crate::{HrError, HrService};

/// Once an exit: a login somebody opened again afterwards stays open. The company's owner login follows the handover
/// rule instead, and one person with another job here keeps the login they share.
const STILL_OPEN: &str = "SELECT e.id, e.exit_on FROM users u \
     JOIN employees e ON e.org_id = u.org_id AND e.id = u.employee_id \
     WHERE u.org_id = $1 AND ($3::uuid IS NULL OR e.id = $3) \
       AND u.is_active AND NOT u.is_tenant_ops \
       AND e.employment_status = 'EXITED' AND (e.exit_on IS NULL OR e.exit_on < $2) \
       AND NOT EXISTS (SELECT 1 FROM audit_events a \
            WHERE a.org_id = u.org_id AND a.target_type = 'user' AND a.target_id = u.id::text \
              AND a.action = 'user.access.end_on_exit' \
              AND a.occurred_at >= COALESCE((e.exit_on + 1)::timestamp AT TIME ZONE 'Asia/Seoul', '-infinity')) \
       AND NOT EXISTS (SELECT 1 FROM employee_person_bindings own \
            JOIN employee_person_bindings other ON other.org_id = own.org_id AND other.person_id = own.person_id \
            JOIN employees job ON job.org_id = other.org_id AND job.id = other.employee_id \
            WHERE own.org_id = e.org_id AND own.employee_id = e.id AND job.merged_into_employee_id IS NULL \
              AND job.employment_status NOT IN ('EXITED', 'VOIDED')) \
     ORDER BY e.id";

/// Until when somebody who has left may open their own pay slips and certificates: the days the company sets, counted
/// from the end of the last working day. Without a readable setting there are none.
pub(crate) async fn papers_until(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    last_day: Date,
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
    Ok(last_day
        .midnight()
        .assume_offset(time::macros::offset!(+9))
        .checked_add(Duration::days(days.saturating_add(1))))
}

impl HrService {
    /// Each login closes in its own audited transaction; a fault is logged and the next run tries again.
    pub(super) async fn close_leaver_logins(&self, org: OrgId, today: Date) {
        let open: Vec<(Uuid, Option<Date>)> = match with_org_conn::<_, _, HrError>(
            &self.pool,
            org,
            move |tx| {
                Box::pin(async move {
                    Ok(sqlx::query_as(STILL_OPEN)
                        .bind(org.as_uuid())
                        .bind(today)
                        .bind(None::<Uuid>)
                        .fetch_all(tx.as_mut())
                        .await?)
                })
            },
        )
        .await
        {
            Ok(open) => open,
            Err(error) => {
                tracing::warn!(org = %org, error = %error.message, "logins of people who left could not be listed; retrying next run");
                return;
            }
        };
        for (employee, _) in open {
            let closed = with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
                Box::pin(async move {
                    // The person first, as every writer does; then the list is asked again, for another run may have been here.
                    load_employee_for_lifecycle(tx, *org.as_uuid(), employee).await?;
                    let still: Option<(Uuid, Option<Date>)> = sqlx::query_as(STILL_OPEN)
                        .bind(org.as_uuid())
                        .bind(today)
                        .bind(employee)
                        .fetch_optional(tx.as_mut())
                        .await?;
                    let Some((_, last_day)) = still else {
                        return Ok((false, Vec::new()));
                    };
                    let now = OffsetDateTime::now_utc();
                    let papers = match last_day {
                        Some(last_day) => papers_until(tx, org, last_day, now).await?,
                        None => None,
                    };
                    let (_, events) =
                        revoke_privileged_access(tx, org, employee, now, papers, None, now)
                            .await
                            .map_err(HrError::from_kernel)?;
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
