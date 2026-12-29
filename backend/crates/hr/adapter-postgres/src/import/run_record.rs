// SPDX-License-Identifier: LicenseRef-Proprietary
//! Import history reads the stored apply result, never today's roster.

use console_platform_authz::{Feature, Principal};
use console_platform_db::with_org_conn;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Row, postgres::PgRow};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::authz::{HrReach, Tier, hr_reach_in};
use crate::{HrError, HrService};

#[path = "run_left.rs"]
mod left;
#[path = "run_page.rs"]
mod page;
#[path = "run_policy.rs"]
mod policy;
#[path = "run_scoped.rs"]
mod scoped;
#[path = "run_sheets.rs"]
pub(super) mod sheets;
use policy::{ReadPolicy, policy_in_tx};

const DEFAULT_PAGE: i64 = 20;
const MAX_PAGE: i64 = 100;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunListQuery {
    pub limit: Option<i64>,
    pub after: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RunActor {
    pub id: Uuid,
    pub name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct EmployeeImportRun {
    pub id: Uuid,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub scope_limited: bool,
    pub source_filename: String,
    pub status: String,
    pub apply_job_state: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub applied_at: Option<OffsetDateTime>,
    pub applied_by: Option<RunActor>,
    pub apply_summary: Option<Value>,
    /// Only where one run is read whole: what became of each sheet of its file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheets: Option<Value>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub rolled_back_at: Option<OffsetDateTime>,
    pub rolled_back_by: Option<RunActor>,
    pub rollback_reason_code: Option<String>,
    pub rollback_note: Option<String>,
    pub rollback: RunRollback,
    pub allowed: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct RunRollback {
    pub refusal_code: Option<&'static str>,
    pub mode: &'static str,
    #[serde(with = "time::serde::rfc3339::option")]
    pub window_until: Option<OffsetDateTime>,
    pub window_days: i64,
    pub pending_request: Option<PendingRollback>,
    pub job: Option<super::rollback::job::RollbackJobStatus>,
    /// Whose own line stayed when the run was undone; somebody else changes it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<RunActor>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PendingRollback {
    pub id: Uuid,
    pub requested_by: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Serialize)]
pub struct EmployeeImportRunPage {
    pub items: Vec<EmployeeImportRun>,
    pub next_cursor: Option<String>,
}

macro_rules! record_select {
    () => {
        "SELECT r.id, r.source_filename, r.status, r.apply_job->>'state' AS apply_job_state, r.created_at, r.applied_at, \
         r.applied_by, a.display_name AS applied_by_name, \
         CASE WHEN r.status IN ('APPLIED', 'ROLLED_BACK') THEN r.apply_summary END AS apply_summary, r.rolled_back_at, \
         r.rolled_back_by, b.display_name AS rolled_back_by_name, \
         r.rollback_reason_code, r.rollback_note, r.rollback_ledger_complete, r.rollback_job, \
         pending.id AS pending_id, pending.requested_by AS pending_requested_by, pending.created_at AS pending_created_at \
         FROM data_import_runs r \
         LEFT JOIN person_accounts_current a ON a.org_id = r.org_id AND a.id = r.applied_by \
         LEFT JOIN person_accounts_current b ON b.org_id = r.org_id AND b.id = r.rolled_back_by \
         LEFT JOIN LATERAL (SELECT c.id, c.requested_by, c.created_at FROM change_requests c \
           WHERE c.org_id = r.org_id AND c.subject_type = 'DATA_IMPORT_RUN' AND c.subject_id = r.id \
             AND c.kind = 'IMPORT_ROLLBACK' AND c.status = 'OPEN' \
           ORDER BY c.created_at DESC, c.id DESC LIMIT 1) pending ON true \
         WHERE r.org_id = $1 AND r.entity_type = 'employee_hr' "
    };
}

fn record(row: PgRow, policy: &ReadPolicy) -> Result<EmployeeImportRun, HrError> {
    let actor = |id: &str, name: &str| -> Result<Option<RunActor>, HrError> {
        let id: Option<Uuid> = row.try_get(id)?;
        id.map(|id| {
            Ok(RunActor {
                id,
                name: row.try_get(name)?,
            })
        })
        .transpose()
    };
    let applied_at: Option<OffsetDateTime> = row.try_get("applied_at")?;
    let window_until = if policy.setup {
        None
    } else {
        applied_at.map(|applied| applied + Duration::days(policy.window_days))
    };
    let pending_request = row
        .try_get::<Option<Uuid>, _>("pending_id")?
        .map(|id| {
            Ok::<_, HrError>(PendingRollback {
                id,
                requested_by: row.try_get("pending_requested_by")?,
                created_at: row.try_get("pending_created_at")?,
            })
        })
        .transpose()?;
    let mut status: String = row.try_get("status")?;
    let apply_job_state: Option<String> = row.try_get("apply_job_state")?;
    let job = row
        .try_get::<Option<Value>, _>("rollback_job")?
        .map(serde_json::from_value::<super::rollback::job::RollbackJobStatus>)
        .transpose()
        .map_err(|_| HrError::internal("stored rollback job is unreadable"))?;
    let running = job.as_ref().is_some_and(|j| j.state == "queued");
    let can_preview = !running
        && status == "APPLIED"
        && row.try_get::<bool, _>("rollback_ledger_complete")?
        && apply_job_state
            .as_deref()
            .is_none_or(|state| state == "done")
        && pending_request.is_none()
        && applied_at.is_some_and(|applied| {
            console_hr_domain::import::rollback::basis(
                policy.setup,
                applied,
                policy.now,
                policy.window_days,
                policy.routed,
            )
            .is_ok()
        });
    let refusal_code = if status == "APPLIED" && pending_request.is_none() {
        console_hr_domain::import::rollback::check_run(
            &status,
            row.try_get("rollback_ledger_complete")?,
            false,
        )
        .and_then(|()| applied_at.ok_or("import_run_not_applied"))
        .and_then(|at| {
            console_hr_domain::import::rollback::basis(
                policy.setup,
                at,
                policy.now,
                policy.window_days,
                policy.routed,
            )
        })
        .err()
    } else {
        None
    };
    if status == "APPLIED" && pending_request.is_some() {
        status = "ROLLBACK_REQUESTED".into();
    }
    if status == "APPLIED" && running {
        status = "ROLLBACK_RUNNING".into();
    }
    Ok(EmployeeImportRun {
        id: row.try_get("id")?,
        scope_limited: false,
        source_filename: row.try_get("source_filename")?,
        status,
        apply_job_state,
        created_at: row.try_get("created_at")?,
        applied_at,
        applied_by: actor("applied_by", "applied_by_name")?,
        apply_summary: row.try_get("apply_summary")?,
        sheets: None,
        rolled_back_at: row.try_get("rolled_back_at")?,
        rolled_back_by: actor("rolled_back_by", "rolled_back_by_name")?,
        rollback_reason_code: row.try_get("rollback_reason_code")?,
        rollback_note: row.try_get("rollback_note")?,
        rollback: RunRollback {
            refusal_code,
            mode: if policy.setup { "SETUP" } else { "GOVERNED" },
            window_until,
            window_days: policy.window_days,
            pending_request,
            job,
            left: Vec::new(),
        },
        allowed: if can_preview {
            vec!["preview_rollback"]
        } else {
            Vec::new()
        },
    })
}

impl HrService {
    pub async fn import_run(
        &self,
        principal: Principal,
        run: Uuid,
    ) -> Result<EmployeeImportRun, HrError> {
        let reach = hr_reach_in(&principal, Feature::EmployeeDirectoryManage, Tier::Tenant)?;
        with_org_conn::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                if let HrReach::Within { scope, .. } = reach {
                    return scoped::read(
                        tx,
                        *principal.org_id.as_uuid(),
                        scope,
                        Some(run),
                        None,
                        1,
                    )
                    .await?
                    .pop()
                    .ok_or_else(not_found);
                }
                let org = *principal.org_id.as_uuid();
                let row = sqlx::query(concat!(record_select!(), "AND r.id = $2"))
                    .bind(org)
                    .bind(run)
                    .fetch_optional(tx.as_mut())
                    .await?
                    .ok_or_else(not_found)?;
                let mut whole = record(row, &policy_in_tx(tx, org).await?)?;
                whole.sheets = sheets::read(tx, org, run).await?;
                if let Some(Value::Object(summary)) = &mut whole.apply_summary {
                    let held = super::apply_report::held_rows(tx, org, run).await?;
                    let changes: usize = held.iter().map(|row| row.deferred.len()).sum();
                    if changes > 0 {
                        summary.insert("held_changes".to_owned(), changes.into());
                    }
                }
                left::name(tx, org, &mut whole).await?;
                Ok(whole)
            })
        })
        .await
    }

    pub async fn import_runs(
        &self,
        principal: Principal,
        query: RunListQuery,
    ) -> Result<EmployeeImportRunPage, HrError> {
        let reach = hr_reach_in(&principal, Feature::EmployeeDirectoryManage, Tier::Tenant)?;
        let limit = query.limit.unwrap_or(DEFAULT_PAGE);
        if !(1..=MAX_PAGE).contains(&limit) {
            return Err(HrError::validation(format!(
                "limit must be between 1 and {MAX_PAGE}"
            )));
        }
        let after = query.after.as_deref().map(page::cursor).transpose()?;
        with_org_conn::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                let items: Vec<_> = if let HrReach::Within { scope, .. } = reach {
                    scoped::read(
                        tx,
                        *principal.org_id.as_uuid(),
                        scope,
                        None,
                        after,
                        limit + 1,
                    )
                    .await?
                } else {
                    let rows = sqlx::query(concat!(
                        record_select!(),
                        "AND r.status IN ('APPLIED', 'ROLLED_BACK') \
                     AND COALESCE(r.apply_job->>'state', 'done') = 'done' \
                     AND ($2::TIMESTAMPTZ IS NULL OR (r.applied_at, r.id) < ($2, $3)) \
                     ORDER BY r.applied_at DESC, r.id DESC LIMIT $4"
                    ))
                    .bind(*principal.org_id.as_uuid())
                    .bind(after.map(|p| p.0))
                    .bind(after.map(|p| p.1))
                    .bind(limit + 1)
                    .fetch_all(tx.as_mut())
                    .await?;
                    let policy = policy_in_tx(tx, *principal.org_id.as_uuid()).await?;
                    rows.into_iter()
                        .map(|row| record(row, &policy))
                        .collect::<Result<_, _>>()?
                };
                page::page(items, limit)
            })
        })
        .await
    }
}

fn not_found() -> HrError {
    HrError {
        status: http::StatusCode::NOT_FOUND,
        code: "import_run_not_found",
        message: "employee import run not found".into(),
        errors: None,
        refusals: None,
    }
}
