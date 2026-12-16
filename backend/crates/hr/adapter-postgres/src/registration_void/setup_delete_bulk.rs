// SPDX-License-Identifier: LicenseRef-Proprietary
//! `POST /employees/setup-deletes`: during SETUP, the registrations of many people cancelled in
//! one request, each exactly as `DELETE /employees/{id}` cancels one. Everyone who can be
//! cancelled is; everyone refused keeps their record and comes back with the refusal's code.

use console_kernel_core::{AuditAction, AuditEvent, TraceContext, WriteClass};
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use console_settings_domain::SettingKey;
use http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use super::facts::{admit, int_setting};
use super::{SETUP_DELETE, setup_delete_in_tx};
use crate::authz::authorize_hr_org_wide;
use crate::rrn::govern::refused;
use crate::{HrError, HrService};

/// The most ids one request may name, as sent: the roster's selection cap, which one request
/// finishes well inside the request timeout. The tenant's `import.apply.max_rows` is applied
/// inside the transaction as well.
pub const MAX_SETUP_DELETES: usize = 500;

/// `POST /api/v1/employees/setup-deletes`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkSetupDeleteRequest {
    pub employee_ids: Vec<Uuid>,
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

impl HrService {
    /// # Errors
    /// 403 without org-wide `employee_directory_manage`; 409 `phase_not_setup` after go-live;
    /// 409 `import_applying` or `import_rollback_queued` while an import is under way; 422 for
    /// no ids or more than the tenant's `import.apply.max_rows`.
    pub async fn bulk_setup_delete_employees(
        &self,
        principal: Principal,
        body: BulkSetupDeleteRequest,
    ) -> Result<BulkSetupDeleteResponse, HrError> {
        authorize_hr_org_wide(&principal, Feature::EmployeeDirectoryManage)?;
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
                // The tenant's recording lock before any person, as an import's apply, its
                // rollback and a setup removal take it, so none interleave. Waited for two
                // seconds at most: an apply holds it longer than a request may wait.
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
                let max = int_setting(tx, org, SettingKey::ImportApplyMaxRows).await?;
                if i64::try_from(ids.len()).unwrap_or(i64::MAX) > max {
                    return Err(HrError::validation(format!(
                        "at most {max} people are cancelled at once (import.apply.max_rows)"
                    )));
                }
                let mut results = Vec::with_capacity(ids.len());
                let mut events = Vec::with_capacity(ids.len() + 1);
                for &id in &ids {
                    let (result, event) = cancel_one(tx, &principal, id).await?;
                    results.push(result);
                    events.extend(event);
                }
                events.push(batch_event(&principal, &results)?);
                Ok((BulkSetupDeleteResponse { results }, events))
            })
        })
        .await
    }
}

/// One person, as a single setup delete with no version to check. Before go-live the company's
/// own register is the register of record, so a former person inside the worker register period
/// is kept on that basis rather than asked about. A refusal (4xx) rolls back only this person's
/// writes; any other failure aborts the whole request.
async fn cancel_one(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    principal: &Principal,
    id: Uuid,
) -> Result<(BulkSetupDeleteResult, Option<AuditEvent>), HrError> {
    sqlx::query("SAVEPOINT setup_delete_one")
        .execute(tx.as_mut())
        .await?;
    match setup_delete_in_tx(tx, principal, id, (true, SETUP_DELETE), None).await {
        Ok((_, mut event)) => {
            // Nobody was asked about the register: before go-live the company's own register is
            // the register of record, and the event says so rather than reading as a confirmation.
            if let Some(after) = event
                .after
                .as_mut()
                .and_then(serde_json::Value::as_object_mut)
            {
                after.insert("register_kept_basis".into(), json!("setup_phase"));
            }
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
