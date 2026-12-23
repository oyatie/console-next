// SPDX-License-Identifier: LicenseRef-Proprietary
//! A bulk job's reads and its stop. A job is its submitter's: anyone else needs the act's authority over the whole
//! tenant, and to everyone else it does not exist (404).

use console_kernel_core::{KernelError, OrgId};
use console_platform_authz::{Feature, Principal};
use console_platform_db::{with_audits, with_org_conn};
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{BulkAct, EmployeeBulkJob, JOB_COLUMNS, batch_event, job_from_row, progress_event};
use crate::authz::HrCaseFacts;
use crate::lifecycle::action_refusals::require_tenant_permissions;
use crate::{HrError, HrService};
use console_platform_authz::cedar_pbac::visible::load_facts;

/// `GET /employees/bulk-jobs`: the caller's own jobs, a job at work first.
#[derive(Debug, Serialize)]
pub struct BulkJobList {
    pub items: Vec<EmployeeBulkJob>,
}

/// `GET /employees/bulk-jobs/{id}/items` query.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkJobItemsQuery {
    /// `pending`, `done`, `refused` or `failed`; every person when absent.
    pub state: Option<String>,
    /// The last `employee_id` of the previous page.
    pub cursor: Option<Uuid>,
    pub limit: Option<i64>,
}

/// One person of a job and their outcome.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct BulkJobItem {
    pub employee_id: Uuid,
    /// The person's current name for a reader who sees the whole roster; absent once their record is gone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The person's employee number, for the same readers as `name`: what tells two people of one name apart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_number: Option<String>,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub processed_at: Option<OffsetDateTime>,
}

#[derive(Debug, Serialize)]
pub struct BulkJobItemPage {
    pub items: Vec<BulkJobItem>,
    pub next_cursor: Option<Uuid>,
}

const ITEM_STATES: [&str; 4] = ["pending", "done", "refused", "failed"];
const MAX_ITEM_PAGE: i64 = 500;

fn not_found() -> HrError {
    HrError::from_kernel(KernelError::not_found("bulk job not found"))
}

/// The job, locked when `lock`, if `principal` may see it: its submitter, or a holder of the act's authority over
/// the whole tenant. Everyone else gets 404, as for another tenant's job.
async fn visible_job(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    id: Uuid,
    lock: bool,
) -> Result<EmployeeBulkJob, HrError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {JOB_COLUMNS} FROM employee_bulk_jobs WHERE org_id = $1 AND id = $2{}",
        if lock { " FOR UPDATE" } else { "" }
    )))
    .bind(principal.org_id.as_uuid())
    .bind(id)
    .fetch_optional(tx.as_mut())
    .await?
    .ok_or_else(not_found)?;
    let job = job_from_row(&row)?;
    let own = job.requested_by == *principal.user_id.as_uuid();
    // Anyone else needs the act's own key over the whole tenant, read live as a request reads it; a job of an act
    // this binary does not know is its submitter's alone.
    let key = BulkAct::from_code(&job.act).map(BulkAct::feature);
    if own
        || match key {
            Some(key) => require_tenant_permissions(tx, principal, &[key])
                .await
                .is_ok(),
            None => false,
        }
    {
        Ok(job)
    } else {
        Err(not_found())
    }
}

/// Clears the name, employee number and outcome text of each person the reader's live grants do not let them read:
/// a refusal or failure keeps only the code `out_of_scope`, since its own code and message can tell of the record.
async fn unname_unreadable(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    items: &mut [BulkJobItem],
) -> Result<(), HrError> {
    let reader = *principal.user_id.as_uuid();
    let ids: Vec<Uuid> = items.iter().map(|item| item.employee_id).collect();
    let facts = load_facts(tx, principal.org_id, reader)
        .await
        .map_err(HrError::from_kernel)?;
    let people = HrCaseFacts::load(tx, reader, &ids).await?;
    for item in items.iter_mut() {
        if !people.readable(&facts, principal.org_id, item.employee_id)? {
            item.name = None;
            item.employee_number = None;
            item.message = None;
            item.code = matches!(item.state.as_str(), "refused" | "failed")
                .then(|| "out_of_scope".to_owned());
        }
    }
    Ok(())
}

impl HrService {
    /// `GET /employees/bulk-jobs/{id}`.
    ///
    /// # Errors
    /// 404 for a job the caller may not see.
    pub async fn bulk_job(
        &self,
        principal: &Principal,
        id: Uuid,
    ) -> Result<EmployeeBulkJob, HrError> {
        let principal = principal.clone();
        with_org_conn::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move { visible_job(tx, &principal, id, false).await })
        })
        .await
    }

    /// `GET /employees/bulk-jobs?act=`: the caller's 20 jobs, of one act when named: a running or stopping job
    /// first, then a queued one, then the newest, so the job a screen features is always in the page.
    ///
    /// # Errors
    /// 422 for an unknown act.
    pub async fn my_bulk_jobs(
        &self,
        principal: &Principal,
        act: Option<&str>,
    ) -> Result<BulkJobList, HrError> {
        let act = act
            .map(|code| BulkAct::from_code(code).ok_or_else(|| HrError::validation("unknown act")))
            .transpose()?
            .map(BulkAct::code);
        let (org, user) = (*principal.org_id.as_uuid(), *principal.user_id.as_uuid());
        let rows = with_org_conn::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                Ok(sqlx::query(sqlx::AssertSqlSafe(format!(
                    "SELECT {JOB_COLUMNS} FROM employee_bulk_jobs \
                      WHERE org_id = $1 AND requested_by = $2 AND ($3::text IS NULL OR act = $3) \
                      ORDER BY state IN ('running', 'stopping') DESC, state = 'queued' DESC, \
                        created_at DESC, id DESC LIMIT 20"
                )))
                .bind(org)
                .bind(user)
                .bind(act)
                .fetch_all(tx.as_mut())
                .await?)
            })
        })
        .await?;
        let items = rows.iter().map(job_from_row).collect::<Result<_, _>>()?;
        Ok(BulkJobList { items })
    }

    /// `GET /employees/bulk-jobs/{id}/items`: a page of the job's people in id order, with their outcomes.
    ///
    /// # Errors
    /// 404 for a job the caller may not see; 422 for an unknown state.
    pub async fn bulk_job_items(
        &self,
        principal: &Principal,
        id: Uuid,
        query: BulkJobItemsQuery,
    ) -> Result<BulkJobItemPage, HrError> {
        if query
            .state
            .as_deref()
            .is_some_and(|s| !ITEM_STATES.contains(&s))
        {
            return Err(HrError::validation(
                "state must be pending, done, refused or failed",
            ));
        }
        let limit = query.limit.unwrap_or(100).clamp(1, MAX_ITEM_PAGE);
        let principal = principal.clone();
        let mut items: Vec<BulkJobItem> =
            with_org_conn::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
                Box::pin(async move {
                    visible_job(tx, &principal, id, false).await?;
                    let mut items: Vec<BulkJobItem> = sqlx::query_as(
                        "SELECT i.employee_id, e.name, e.employee_number, i.state, i.code, i.message, i.processed_at \
                           FROM employee_bulk_job_items i \
                           LEFT JOIN person_employees_current e ON e.org_id = i.org_id AND e.id = i.employee_id \
                          WHERE i.org_id = $1 AND i.job_id = $2 AND ($3::text IS NULL OR i.state = $3) \
                            AND ($4::uuid IS NULL OR i.employee_id > $4) \
                          ORDER BY i.employee_id LIMIT $5",
                    )
                    .bind(principal.org_id.as_uuid())
                    .bind(id)
                    .bind(query.state)
                    .bind(query.cursor)
                    .bind(limit + 1)
                    .fetch_all(tx.as_mut())
                    .await?;
                    // A reader of the whole roster sees every name; any other reader only the names its grants
                    // reach, so an id a scoped submitter named outside their scope stays an id.
                    if require_tenant_permissions(tx, &principal, &[Feature::EmployeeDirectoryRead])
                        .await
                        .is_err()
                    {
                        unname_unreadable(tx, &principal, &mut items).await?;
                    }
                    Ok(items)
                })
            })
            .await?;
        let more = i64::try_from(items.len()).unwrap_or(i64::MAX) > limit;
        if more {
            items.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
        }
        let next_cursor = more
            .then(|| items.last().map(|item| item.employee_id))
            .flatten();
        Ok(BulkJobItemPage { items, next_cursor })
    }

    /// `POST /employees/bulk-jobs/{id}/stop`: a queued job is cancelled at once (nobody was touched); a running one
    /// finishes the batch it is in and then stops, the people not reached left as they were. A job that already
    /// ended, or is stopping, is answered as it is.
    ///
    /// # Errors
    /// 404 for a job the caller may not see.
    pub async fn stop_bulk_job(
        &self,
        principal: &Principal,
        id: Uuid,
    ) -> Result<EmployeeBulkJob, HrError> {
        let principal = principal.clone();
        let org: OrgId = principal.org_id;
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                // Locked: a driver in a batch of this job holds it until the batch commits.
                let job = visible_job(tx, &principal, id, true).await?;
                let next = match job.state.as_str() {
                    "queued" => "cancelled",
                    "running" => "stopping",
                    _ => return Ok((job, Vec::new())),
                };
                let row = sqlx::query(sqlx::AssertSqlSafe(format!(
                    "UPDATE employee_bulk_jobs SET state = $3, stopped_by = $4, \
                       finished_at = CASE WHEN $3 = 'cancelled' THEN now() END, \
                       params = CASE WHEN $3 = 'cancelled' THEN '{{}}' ELSE params END, \
                       principal = CASE WHEN $3 = 'cancelled' THEN '{{}}' ELSE principal END \
                      WHERE org_id = $1 AND id = $2 RETURNING {JOB_COLUMNS}"
                )))
                .bind(org.as_uuid())
                .bind(id)
                .bind(next)
                .bind(principal.user_id.as_uuid())
                .fetch_one(tx.as_mut())
                .await?;
                let job = job_from_row(&row)?;
                let mut events = vec![progress_event(org, &job)?];
                if next == "cancelled"
                    && let Some(act) = BulkAct::from_code(&job.act)
                {
                    events.push(batch_event(act, org, &job)?);
                }
                Ok((job, events))
            })
        })
        .await
    }
}
