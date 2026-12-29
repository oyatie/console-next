// SPDX-License-Identifier: LicenseRef-Proprietary
//! `POST /employees/setup-deletes`: during SETUP, the registrations of many people cancelled in
//! one request, each exactly as `DELETE /employees/{id}` cancels one. Everyone who can be
//! cancelled is; everyone refused keeps their record and comes back with the refusal's code.

use console_kernel_core::{AuditAction, AuditEvent, TraceContext, WriteClass};
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use super::facts::admit;
use super::{SETUP_DELETE, setup_delete_in_tx};
use crate::authz::Tier;
use crate::authz::authorize_hr_org_wide;
use crate::bulk_job::{BulkAct, EmployeeBulkJob, insert, replay, resolve_targets};
use crate::lifecycle::action_refusals::require_tenant_permissions;
use crate::lifecycle::bulk_selection::BulkSelection;
use crate::rrn::govern::refused;
use crate::{HrError, HrService};

/// The most ids one request may name, as sent: about a third of what one request finishes inside
/// the 30 s request timeout, MAX = 30 s / 3 / s, where s is the measured cost per person. On a
/// release build, warm, one service call on the runtime role in a tenant of 8,550 (a laptop under
/// heavy load, 2026-12-16), 500, 1,000 and 2,000 people took 8.7 s, 17.2 s and 28.4 s: s = 17.5 ms
/// at worst, so 30 / 3 / 0.0175 = 571, kept at 550. The cost is linear to 2,000; a far larger
/// request is not (5,000 took several minutes). The browser sends a bigger selection as several
/// requests of this size.
pub const MAX_SETUP_DELETES: usize = 550;

/// `POST /api/v1/employees/setup-deletes`: the people by id, or (as a job only) by the roster's filter.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BulkSetupDeleteRequest {
    #[serde(default)]
    pub employee_ids: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<BulkSelection>,
}

/// One person's answer: cancelled, or refused with the code a single delete would give.
#[derive(Debug, Clone, Serialize)]
pub struct BulkSetupDeleteResult {
    pub employee_id: Uuid,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct BulkSetupDeleteResponse {
    /// One per distinct id, in id order.
    pub results: Vec<BulkSetupDeleteResult>,
}

/// Whether another record was merged into `$employee`: such people go last, as the duplicate, selected with them, has
/// to go first. `$1` is the organization.
/// shortcut: one step deep, so the last of a chain of merges may need a second press; order by depth if chains turn up.
macro_rules! merged_into {
    ($employee:literal) => {
        concat!(
            $employee,
            " IN (SELECT r.merged_into_employee_id FROM employee_identity_resolutions r \
                   WHERE r.org_id = $1 AND r.merged_into_employee_id IS NOT NULL)"
        )
    };
}
pub(crate) use merged_into;

impl HrService {
    /// # Errors
    /// 403 without org-wide `employee_directory_manage`; 409 `phase_not_setup` after go-live;
    /// 409 `import_applying` or `import_rollback_queued` while an import is under way; 422 for
    /// no ids or more than [`MAX_SETUP_DELETES`].
    pub async fn bulk_setup_delete_employees(
        &self,
        principal: Principal,
        body: BulkSetupDeleteRequest,
    ) -> Result<BulkSetupDeleteResponse, HrError> {
        authorize_hr_org_wide(&principal, Feature::EmployeeDirectoryManage)?;
        if body.selection.is_some() {
            return Err(HrError::validation(
                "a selection is cancelled as a job: send it with Prefer: respond-async",
            ));
        }
        if body.employee_ids.is_empty() || body.employee_ids.len() > MAX_SETUP_DELETES {
            return Err(HrError::validation(format!(
                "employee_ids must name between 1 and {MAX_SETUP_DELETES} people"
            )));
        }
        // Sorted, so people are locked in one order whoever asks; a repeated id is one person.
        let ids: Vec<Uuid> = body
            .employee_ids
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let org = *principal.org_id.as_uuid();
        with_audits::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                open_setup_delete_batch(tx, org).await?;
                let ids: Vec<Uuid> = sqlx::query_scalar(concat!(
                    "SELECT id FROM unnest($2::uuid[]) id ORDER BY ",
                    merged_into!("id"),
                    ", id"
                ))
                .bind(org)
                .bind(&ids)
                .fetch_all(tx.as_mut())
                .await?;
                let mut results = Vec::with_capacity(ids.len());
                let mut events = Vec::with_capacity(ids.len() + 1);
                for &id in &ids {
                    let (result, event) = cancel_one(tx, &principal, id).await?;
                    results.push(result);
                    events.extend(event);
                }
                results.sort_by_key(|result| result.employee_id);
                events.push(batch_event(&principal, &results)?);
                Ok((BulkSetupDeleteResponse { results }, events))
            })
        })
        .await
    }
    /// `POST /employees/setup-deletes` with `Prefer: respond-async`: the people (any number, by id or by the
    /// roster's filter) cancelled as a background job, and the job answered at once. The same Idempotency-Key and
    /// body answer the same job.
    ///
    /// # Errors
    /// 403 without org-wide `employee_directory_manage`; 409 `phase_not_setup` after go-live; 409
    /// `bulk_selection_changed` when the filter no longer matches the confirmed count; 409 `idempotency_key_reused`;
    /// 422 for no people, both ids and a selection, or more than [`crate::bulk_job::MAX_JOB_ITEMS`].
    pub async fn submit_setup_delete_job(
        &self,
        principal: Principal,
        idempotency_key: String,
        body: BulkSetupDeleteRequest,
    ) -> Result<(EmployeeBulkJob, bool), HrError> {
        authorize_hr_org_wide(&principal, Feature::EmployeeDirectoryManage)?;
        let act = BulkAct::SetupDelete;
        let fingerprint = format!("{}:{}", act.code(), json!(&body));
        let org = *principal.org_id.as_uuid();
        with_audits::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                let user = *principal.user_id.as_uuid();
                if let Some(job) = replay(tx, (org, user), &idempotency_key, &fingerprint).await? {
                    return Ok(((job, false), Vec::new()));
                }
                // The grants each batch will read, read now: a role without a grant is refused here, not later.
                require_tenant_permissions(tx, &principal, &[Feature::EmployeeDirectoryManage])
                    .await?;
                admit(tx, org, WriteClass::SetupVoid).await?;
                let caller = (&principal, Feature::EmployeeDirectoryManage, Tier::Tenant);
                let ids = resolve_targets(tx, caller, &body.employee_ids, body.selection.as_ref())
                    .await?;
                let key = (idempotency_key.as_str(), fingerprint.as_str());
                let (job, created, events) =
                    insert(tx, &principal, act, key, json!({}), &ids).await?;
                Ok(((job, created), events))
            })
        })
        .await
    }
}

/// A batch's checks before any person: the tenant's recording lock (as an import's apply, its rollback and a setup
/// removal take it, so none interleave; waited for two seconds at most, since an apply holds it longer), the setup
/// phase, and no import applying or rolling back.
///
/// # Errors
/// 409 `import_applying` or `import_rollback_queued`; 409 `phase_not_setup`.
pub(crate) async fn open_setup_delete_batch(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: Uuid,
) -> Result<(), HrError> {
    if !crate::import::identities::lock_recording_within(tx, org, "2s").await? {
        return Err(refused(
            StatusCode::CONFLICT,
            "import_applying",
            "an import is applying or rolling back; cancel the registrations once it has finished",
        ));
    }
    admit(tx, org, WriteClass::SetupVoid).await?;
    // An apply releases the lock between its chunks; its job state says it is still running.
    if let Some(code) = crate::setup_removal::people::busy(tx, org).await? {
        return Err(refused(
            StatusCode::CONFLICT,
            code,
            "an import is applying or rolling back; cancel the registrations once it has finished",
        ));
    }
    Ok(())
}

/// One person's setup delete inside a batch, with no version to check (its event records the setup phase as the
/// register's basis).
pub(crate) async fn setup_delete_one(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    principal: &Principal,
    id: Uuid,
) -> Result<AuditEvent, HrError> {
    setup_delete_in_tx(tx, principal, id, SETUP_DELETE, (None, &[]))
        .await
        .map(|(_, event)| event)
}

/// One person, as a single setup delete with no version to check (its event records the setup
/// phase as the register's basis). A refusal (4xx) rolls back only this person's writes; any
/// other failure aborts the whole request.
async fn cancel_one(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    principal: &Principal,
    id: Uuid,
) -> Result<(BulkSetupDeleteResult, Option<AuditEvent>), HrError> {
    sqlx::query("SAVEPOINT setup_delete_one")
        .execute(tx.as_mut())
        .await?;
    match setup_delete_one(tx, principal, id).await {
        Ok(event) => {
            sqlx::query("RELEASE SAVEPOINT setup_delete_one")
                .execute(tx.as_mut())
                .await?;
            let done = BulkSetupDeleteResult {
                employee_id: id,
                ok: true,
                code: None,
                message: None,
            };
            Ok((done, Some(event)))
        }
        Err(error) if error.status.is_client_error() => {
            sqlx::query("ROLLBACK TO SAVEPOINT setup_delete_one")
                .execute(tx.as_mut())
                .await?;
            sqlx::query("RELEASE SAVEPOINT setup_delete_one")
                .execute(tx.as_mut())
                .await?;
            let refusal = BulkSetupDeleteResult {
                employee_id: id,
                ok: false,
                code: Some(error.code),
                message: Some(error.message),
            };
            Ok((refusal, None))
        }
        Err(error) => Err(error),
    }
}

/// The batch's counts; each cancelled person has their own `employee.setup_delete` row.
fn batch_event(
    principal: &Principal,
    results: &[BulkSetupDeleteResult],
) -> Result<AuditEvent, HrError> {
    let cancelled = results.iter().filter(|r| r.ok).count();
    Ok(AuditEvent::new(
        Some(principal.user_id),
        AuditAction::new("employee.setup_delete.bulk").map_err(HrError::from_kernel)?,
        "employee_setup_delete_batch",
        Uuid::new_v4().to_string(),
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_org(principal.org_id)
    .with_snapshots(
        None,
        Some(json!({
            "requested": results.len(),
            "cancelled": cancelled,
            "refused": results.len() - cancelled,
        })),
    ))
}
