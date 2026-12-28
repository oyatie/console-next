// SPDX-License-Identifier: LicenseRef-Proprietary
//! Somebody who left one job here and works on in another keeps every role from before. Whoever administers access looks
//! at them once: a role ends as any other does, or what is left stays.

use console_kernel_core::rfc3339;
use console_platform_authz::Principal;
use console_platform_authz::access::Level;
use console_platform_db::{with_audits, with_org_conn};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::AccessService;
use crate::actor::{Actor, audit};
use crate::error::{AccessError, AccessResult};

/// A login whose roles from before the end of a job nobody has looked at.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct FormerJob {
    pub account: Uuid,
    pub name: String,
    pub company: String,
    pub last_day: Date,
    /// When the last day was over.
    pub since: OffsetDateTime,
    jobs: Vec<Uuid>,
}

/// $2 is one account or NULL for all; nobody is asked about their own roles ($3). The roles come first: few logins hold
/// one, and only their jobs are read.
const OPEN: &str = "WITH held AS (
    SELECT account_id, min(granted_at) AS first FROM access_grants
     WHERE org_id = $1 AND ($2::uuid IS NULL OR account_id = $2) AND account_id <> $3
       AND status IN ('ACTIVE', 'PENDING') AND (valid_to IS NULL OR valid_to > now())
     GROUP BY account_id)
 SELECT u.id AS account, u.display_name AS name, (array_agg(job.company ORDER BY job.exit_on DESC, job.id))[1] AS company,
        max(job.exit_on) AS last_day, max(ended.at) AS since, array_agg(job.id) AS jobs
   FROM held JOIN person_accounts_current u ON u.org_id = $1 AND u.id = held.account_id AND u.is_active
  CROSS JOIN LATERAL person_jobs(u.org_id, u.employee_id) mine
   JOIN employees job ON job.org_id = u.org_id AND job.id = mine.job AND job.employment_status = 'EXITED'
  CROSS JOIN LATERAL (SELECT (job.exit_on + 1)::timestamp AT TIME ZONE 'Asia/Seoul' AS at) ended
  WHERE held.first < ended.at AND ended.at <= now()
    AND COALESCE(person_last_day(u.org_id, u.employee_id) >= (now() AT TIME ZONE 'Asia/Seoul')::date, true)
    AND NOT EXISTS (SELECT 1 FROM audit_events a WHERE a.org_id = u.org_id AND a.target_type = 'user'
          AND a.target_id = u.id::text AND a.action = 'user.access.keep_after_exit' AND a.occurred_at >= ended.at
          AND a.after_snap -> 'jobs' ? job.id::text)
  GROUP BY u.id, u.display_name ORDER BY since, u.id";

async fn open_tx(
    tx: &mut Transaction<'_, Postgres>,
    p: &Principal,
    account: Option<Uuid>,
) -> AccessResult<Vec<FormerJob>> {
    if Actor::load(tx, p)
        .await?
        .require_access(Level::Edit)
        .is_err()
    {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_as(OPEN)
        .bind(p.org_id.as_uuid())
        .bind(account)
        .bind(p.user_id.as_uuid())
        .fetch_all(tx.as_mut())
        .await?)
}

/// The logins this caller is asked about: none for somebody who does not administer access in the whole company.
///
/// # Errors
/// A query failure.
pub async fn open(s: &AccessService, p: &Principal) -> AccessResult<Vec<FormerJob>> {
    let p = p.clone();
    with_org_conn::<_, _, AccessError>(&s.pool, p.org_id, move |tx| {
        Box::pin(async move { open_tx(tx, &p, None).await })
    })
    .await
}

/// What one account can do, with the question for the caller who may answer it.
pub(crate) async fn ask_tx(
    tx: &mut Transaction<'_, Postgres>,
    p: &Principal,
    account: Uuid,
    mut read: Value,
) -> AccessResult<Value> {
    if let Some(job) = open_tx(tx, p, Some(account)).await?.pop() {
        read["former_job"] =
            json!({ "company": job.company, "last_day": job.last_day.to_string() });
    }
    Ok(read)
}

/// What the account still holds stays: written down once, and an answer given twice changes nothing.
///
/// # Errors
/// 403 without access management over the whole company or for one's own roles, 404 for an unknown account.
pub async fn keep(s: &AccessService, p: Principal, account: Uuid) -> AccessResult<Value> {
    if account == *p.user_id.as_uuid() {
        return Err(AccessError::forbidden(
            "self_grant_forbidden",
            "nobody decides about their own roles",
        ));
    }
    with_audits::<_, _, AccessError>(&s.pool, p.org_id, move |tx| {
        Box::pin(async move {
            Actor::load(tx, &p).await?.require_access(Level::Edit)?;
            crate::grants_store::account(tx, p.org_id, account)
                .await?
                .ok_or_else(|| AccessError::not_found("account_not_found", "no such account"))?;
            let events = open_tx(tx, &p, Some(account))
                .await?
                .into_iter()
                .map(|open| {
                    Ok(
                        audit(&p, "user.access.keep_after_exit", "user", account)?.with_snapshots(
                            None,
                            Some(
                                json!({ "jobs": open.jobs, "last_day": open.last_day.to_string() }),
                            ),
                        ),
                    )
                })
                .collect::<AccessResult<Vec<_>>>()?;
            Ok((
                json!({ "account_id": account, "as_of": rfc3339(OffsetDateTime::now_utc())? }),
                events,
            ))
        })
    })
    .await
}
