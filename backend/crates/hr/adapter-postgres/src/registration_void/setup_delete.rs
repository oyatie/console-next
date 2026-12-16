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
use crate::lifecycle::title_reason::coded;
use crate::requests::reason_code;
use crate::{HrError, HrService};

impl HrService {
    /// # Errors
    /// 403 without org-wide `employee_directory_manage`; 409
    /// `phase_not_setup` after go-live (void instead);
    /// 409 `exited_register_confirmation_required`; 409 on a stale version;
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
                let (voided_at, event) = setup_delete_in_tx(
                    tx,
                    &principal,
                    employee_id,
                    (body.register_kept, &reason),
                    expected,
                )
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
/// 404 for an unknown or voided record, 409 on a stale version, 409
/// `exited_register_confirmation_required`, or the void's own refusals.
pub(crate) async fn setup_delete_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    principal: &Principal,
    employee_id: Uuid,
    (register_kept, reason): (bool, &str),
    expected: Option<&str>,
) -> Result<(time::OffsetDateTime, console_kernel_core::AuditEvent), HrError> {
    let org_uuid = *principal.org_id.as_uuid();
    let locked = lock(tx, org_uuid, employee_id).await?;
    // Someone signs in as this person: voiding would destroy the record their account stands on.
    // A link being written holds a key share on the row, so the lock above waits for it to commit.
    let linked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM users WHERE org_id = $1 AND employee_id = $2)",
    )
    .bind(org_uuid)
    .bind(employee_id)
    .fetch_one(tx.as_mut())
    .await?;
    if linked {
        return Err(crate::rrn::govern::refused(
            http::StatusCode::CONFLICT,
            "account_linked",
            "a sign-in account is linked to this person; unlink it before deleting the record",
        ));
    }
    // Another record was merged into this one: voiding it would leave that one pointing at a
    // tombstone.
    let merged_into: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM employee_identity_resolutions \
          WHERE org_id = $1 AND merged_into_employee_id = $2)",
    )
    .bind(org_uuid)
    .bind(employee_id)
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
    check_setup_delete(locked.exit_on(), today, years, register_kept).map_err(coded)?;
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
            "register_kept": register_kept,
            "reason_code": reason,
        }),
    )?;
    Ok((voided_at, event))
}
