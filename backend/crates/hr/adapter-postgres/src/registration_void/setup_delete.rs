//! `DELETE /employees/{id}` during SETUP: the record goes at once. It is
//! voided, tombstoned in the same transaction and its employee number freed;
//! the row stays only as the hidden tombstone, because the registration
//! already wrote append-only history (the ONBOARD personnel order, the
//! person's revisions) that a hard delete could not remove. An EXITED person
//! still inside the worker register period needs the actor's confirmation
//! that the original register is kept.

use console_hr_domain::registration_void::check_setup_delete;
use console_kernel_core::WriteClass;
use console_ontology_canonical_adapter_postgres::employee_void::VoidMark;
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use serde_json::json;
use uuid::Uuid;

use super::apply::{void_event, void_in_tx};
use super::facts::{admit, check_version, lock, today_kst};
use super::{SetupDeleteRequest, VoidOutcome};
use crate::authz::authorize_hr_org_wide;
use crate::requests::reason_code;
use crate::{HrError, HrService};

impl HrService {
    /// # Errors
    /// 403 without org-wide `employee_directory_manage`; 409
    /// `phase_not_setup` after go-live (void instead);
    /// 409 on a stale version;
    /// 404 for an unknown (or already voided) record.
    pub async fn setup_delete_employee(
        &self,
        principal: Principal,
        employee_id: Uuid,
        body: SetupDeleteRequest,
    ) -> Result<VoidOutcome, HrError> {
        authorize_hr_org_wide(&principal, Feature::EmployeeDirectoryManage)?;
        let reason = if body.reason_code.trim().is_empty() {
            super::SETUP_DELETE.to_owned()
        } else {
            reason_code(&body.reason_code, "reason_code")?
        };
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                admit(tx, org_uuid, WriteClass::SetupVoid).await?;
                let expected = Some(body.expected_updated_at.as_str());
                let (voided_at, event) =
                    setup_delete_in_tx(tx, &principal, employee_id, &reason, (expected, false))
                        .await?;
                let outcome = VoidOutcome {
                    employee_id,
                    status: "VOIDED",
                    voided_at: Some(voided_at),
                    review_required: false,
                    pending_request: None,
                };
                Ok((outcome, vec![event]))
            })
        })
        .await
    }
}

/// One registration's setup delete, inside the caller's transaction (the phase admitted there):
/// the record is locked, its version checked when `expected` names one, the worker register rule
/// applied, and the person voided with their personal data destroyed.
///
/// # Errors
/// 404 for an unknown or voided record, 409 on a stale version, or the void's own refusals.
///
/// Before go-live the company's own register is the register of record, so a former person
/// inside the worker register period goes without a question: the event records that basis.
pub(crate) async fn setup_delete_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    principal: &Principal,
    employee_id: Uuid,
    reason: &str,
    (expected, whole_pair): (Option<&str>, bool),
) -> Result<(time::OffsetDateTime, console_kernel_core::AuditEvent), HrError> {
    let org_uuid = *principal.org_id.as_uuid();
    let locked = lock(tx, org_uuid, employee_id).await?;
    super::apply::refuse_linked_account(tx, org_uuid, employee_id).await?;
    // Another record was merged into this one: voiding it would leave that one pointing at a
    // tombstone. Start over removes the whole pair, the merged record first (`whole_pair`): once
    // that one is voided (hidden from this read), nothing live points here.
    let merged_into: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM employee_identity_resolutions r \
          WHERE r.org_id = $1 AND r.merged_into_employee_id = $2 AND (NOT $3 OR EXISTS \
            (SELECT 1 FROM employees e WHERE e.org_id = r.org_id AND e.id = r.employee_id)))",
    )
    .bind(org_uuid)
    .bind(employee_id)
    .bind(whole_pair)
    .fetch_one(tx.as_mut())
    .await?;
    if merged_into {
        return Err(crate::rrn::govern::refused(
            http::StatusCode::CONFLICT,
            "employee_merged_into",
            "another record was merged into this person; their record cannot be deleted",
        ));
    }
    if let Some(expected) = expected {
        check_version(&locked, expected)?;
    }
    let years = super::register_years(tx, org_uuid).await?;
    let today = today_kst(tx).await?;
    let inside = check_setup_delete(locked.exit_on(), today, years, false).is_err();
    let mark = VoidMark {
        voided_by: *principal.user_id.as_uuid(),
        reason_code: reason,
        mode: "SETUP",
    };
    let voided_at = void_in_tx(tx, org_uuid, employee_id, &mark, Some(true)).await?;
    let event = void_event(
        principal,
        "employee.setup_delete",
        employee_id,
        json!({
            "employee_number": locked.employee_number,
            "status_before": &locked.status,
            "register_kept": true,
            "register_kept_basis": "setup_phase",
            "inside_register_period": i64::from(inside),
            "reason_code": reason,
        }),
    )?;
    Ok((voided_at, event))
}
