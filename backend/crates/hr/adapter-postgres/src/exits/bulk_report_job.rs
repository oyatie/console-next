// SPDX-License-Identifier: LicenseRef-Proprietary
//! Exits reported for any number of people as a background job: the submit, each batch's checks, and the report of
//! a batch with the same checks and writes as one request of `POST /hr/exit-cases/bulk`, each person's scope read
//! from the submitter's grants as they stand at that batch.

use console_hr_domain::text::{normalize_date_text, normalize_limited_text, parse_yyyy_mm_dd};
use console_kernel_core::{AuditEvent, KernelError};
use console_platform_authz::cedar_pbac::visible::load_facts;
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::authz::Tier;
use crate::bulk_job::{BulkAct, EmployeeBulkJob, insert, replay, resolve_targets};
use crate::exits::bulk_report::{
    BulkExitCaseItemInput, BulkExitCaseItemResult, BulkReportExitCasesRequest, ExitFields,
    report_items,
};
use crate::exits::reason::checked_exit_reason;
use crate::{HrError, HrService};

/// The exit every person of a job is reported with, as submitted.
#[derive(Serialize, Deserialize)]
struct ExitParams {
    effective_exit_date: String,
    site_manager_note: String,
    exit_reason_code: Option<String>,
}

fn params_of(params: &Value) -> Result<ExitParams, HrError> {
    serde_json::from_value(params.clone())
        .map_err(|_| HrError::internal("the exit job's fields could not be read"))
}

impl HrService {
    /// `POST /hr/exit-cases/bulk` with `Prefer: respond-async`: the same exit for any number of people, named by id
    /// or by the roster filter (resolved now, within the caller's reach), reported in batches. The same key and body
    /// answer the job already made.
    ///
    /// # Errors
    /// 403 when the caller's grants reach nobody for reporting exits; 422 for a bad date, note or reason, or a
    /// person tied to a branch or an absence alert (reported on their own); 409 for a reused key or a filter that
    /// no longer matches the count the caller saw.
    pub async fn submit_exit_report_job(
        &self,
        principal: Principal,
        idempotency_key: String,
        body: BulkReportExitCasesRequest,
    ) -> Result<(EmployeeBulkJob, bool), HrError> {
        let act = BulkAct::Exit;
        if body
            .items
            .iter()
            .any(|item| item.branch_id.is_some() || item.absence_alert_id.is_some())
        {
            return Err(HrError::validation(
                "a job takes people by id alone; report an exit tied to a branch or an absence alert on its own",
            ));
        }
        let fingerprint = format!("{}:{}", act.code(), json!(&body));
        let params = ExitParams {
            effective_exit_date: normalize_date_text(&body.effective_exit_date)?,
            site_manager_note: normalize_limited_text(
                body.site_manager_note,
                1000,
                "site_manager_note",
            )?,
            exit_reason_code: body.exit_reason_code,
        };
        parse_yyyy_mm_dd(&params.effective_exit_date)?;
        let ids: Vec<Uuid> = body.items.iter().map(|item| item.employee_id).collect();
        let selection = body.selection;
        let org = *principal.org_id.as_uuid();
        with_audits::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                let user = *principal.user_id.as_uuid();
                if let Some(job) = replay(tx, (org, user), &idempotency_key, &fingerprint).await? {
                    return Ok(((job, false), Vec::new()));
                }
                // What each batch reads, read now: a role without a grant is refused here, not later.
                reaches_someone(tx, &principal).await?;
                let reason = params.exit_reason_code.as_deref();
                checked_exit_reason(tx, principal.org_id, reason, &params.site_manager_note)
                    .await?;
                // The filter resolves to the people the caller's roster counted (their reach to read it); each
                // batch then refuses anyone outside their reach to report an exit.
                let caller = (&principal, Feature::EmployeeDirectoryRead, Tier::Branch);
                let ids = resolve_targets(tx, caller, &ids, selection.as_ref()).await?;
                let key = (idempotency_key.as_str(), fingerprint.as_str());
                let (job, created, events) =
                    insert(tx, &principal, act, key, json!(params), &ids).await?;
                Ok(((job, created), events))
            })
        })
        .await
    }
}

/// The account's grants as they stand now reach someone for reporting exits; the session's role counts for nothing.
async fn reaches_someone(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
) -> Result<(), HrError> {
    let facts = load_facts(tx, principal.org_id, *principal.user_id.as_uuid())
        .await
        .map_err(HrError::from_kernel)?;
    let nodes = facts
        .permitted_nodes(Feature::ExitCaseReport.as_str())
        .map_err(|e| HrError::internal(format!("exit scope facts unavailable: {e}")))?;
    if nodes.is_empty() {
        return Err(HrError::from_kernel(KernelError::forbidden(
            "this account's grants do not reach anyone for reporting exits",
        )));
    }
    Ok(())
}

/// A batch's checks before any person: the submitter's grants still reach someone, and the reason is still one the
/// tenant offers.
pub(crate) async fn open_exit_batch(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    params: &Value,
) -> Result<(), HrError> {
    reaches_someone(tx, principal).await.map_err(|mut error| {
        error.message = "the submitter's grants no longer reach anyone for reporting exits; \
                         the people not reached were left as they were"
            .to_owned();
        error
    })?;
    let params = params_of(params)?;
    let reason = params.exit_reason_code.as_deref();
    checked_exit_reason(tx, principal.org_id, reason, &params.site_manager_note).await?;
    Ok(())
}

/// The job's exit reported for `ids` in the batch's transaction: each person's answer and the events to write.
pub(crate) async fn report_exits(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    params: &Value,
    ids: &[Uuid],
) -> Result<(Vec<BulkExitCaseItemResult>, Vec<AuditEvent>), HrError> {
    let params = params_of(params)?;
    let items: Vec<BulkExitCaseItemInput> = ids
        .iter()
        .map(|&employee_id| BulkExitCaseItemInput {
            employee_id,
            branch_id: None,
            absence_alert_id: None,
        })
        .collect();
    let exit = ExitFields {
        date: &params.effective_exit_date,
        parsed: parse_yyyy_mm_dd(&params.effective_exit_date)?,
        note: &params.site_manager_note,
        reason_code: params.exit_reason_code.as_deref(),
    };
    report_items(tx, principal, &items, &exit, true).await
}
