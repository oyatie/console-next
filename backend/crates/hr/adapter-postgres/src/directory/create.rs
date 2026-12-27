//! Employee-binding checks shared by employee creation and lifecycle transfers.

use console_hr_domain::profile::enums::EmploymentType;
use console_hr_domain::text::parse_yyyy_mm_dd;
use console_kernel_core::KernelError;
use console_leave_adapter_postgres::PgLeaveStore;
use console_ontology_canonical_adapter_postgres::employment;
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use http::StatusCode;
use sqlx::Postgres;
use uuid::Uuid;

use crate::authz::{authorize_hr_place, hr_reach};
use crate::digest::sha256_hex;
use crate::directory::audit::employee_create_audit;
use crate::directory::create_checks::{
    employee_number_taken, registration_checks, same_name_same_hire_date_warning,
};
use crate::directory::create_core::create_employee_core;
use crate::directory::create_exception::record_duplicate_exception;
use crate::directory::create_facts::minimum_wage_warning;
use crate::directory::create_guard::registration_key_reused;
use crate::directory::create_placement::place_registration;
use crate::directory::home_branch::assign_home_branch_if_unset;
use crate::directory::normalize::normalize_create_employee_request;
use crate::directory::read_detail::serve_pay;
use crate::directory::read_warnings::{same_name_in_unit, visible_warnings};
use crate::directory::types::{
    CreateEmployeeRequest, EmployeeCreateWarning, EmployeeDetailResponse,
    NormalizedCreateEmployeeRequest,
};
use crate::{HrError, HrService};

/// The unit name for an employee binding, or the refusal: 404 when the unit is
/// not visible in this tenant (foreign or missing), 422 when it exists but is
/// dissolved or not a Site/Department/Team.
pub async fn require_assignable_org_unit(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    org_unit_id: Uuid,
) -> Result<String, HrError> {
    if let Some(name) = employment::assignable_org_unit_name(tx, org_uuid, org_unit_id).await? {
        return Ok(name);
    }
    if employment::ensure_org_unit_exists(tx, org_uuid, org_unit_id)
        .await
        .is_ok()
    {
        return Err(HrError::validation(
            "org_unit_id must be an ACTIVE site, department, or team",
        ));
    }
    Err(HrError::from_kernel(KernelError::not_found(
        "org unit was not found in this organization",
    )))
}

/// BW-19 3: the two unique-violation causes of a create get their own codes:
/// the idempotency reservation's constraint is `idempotency_key_reused`; the
/// employee number uniqueness (the 0183 trigger, which names no constraint)
/// is `employee_number_taken`. The pre-write check names the holder; this
/// mapping covers the race it cannot see.
pub fn employee_create_db_error(error: sqlx::Error) -> HrError {
    if let Some(database) = error.as_database_error()
        && database.code().is_some_and(|code| code == "23505")
    {
        return if database
            .constraint()
            .is_some_and(|name| name.contains("idempotency"))
        {
            registration_key_reused()
        } else if database
            .constraint()
            .is_some_and(|name| name == "employees_prehire_not_issued_identity_idx")
        {
            HrError {
                errors: None,
                status: StatusCode::CONFLICT,
                code: "duplicate_candidate",
                message: "a pending hire with the same name and birth date already exists without an issued identifier".to_owned(),
                refusals: None,
            }
        } else {
            employee_number_taken(None)
        };
    }
    HrError::from(error)
}

pub use super::employee_number::{
    format_employee_number, next_employee_number, next_employee_sequence, sequence_of,
};

/// The registration transaction of `POST /api/v1/employees` (everything but
/// the audit row and the post-commit home-branch routing): the BW-19 checks,
/// the core write, the duplicate-override exception and the same-day warning.
/// Returns the employee, whether this was a replay, and the warning.
pub async fn register_in_tx(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    principal: &Principal,
    request: &NormalizedCreateEmployeeRequest,
    employee_id: Uuid,
) -> Result<(EmployeeDetailResponse, bool, Option<EmployeeCreateWarning>), HrError> {
    let (org, actor) = (principal.org_id, principal.user_id);
    let org_uuid = *org.as_uuid();
    let request_hash = sha256_hex(
        serde_json::to_string(request)
            .map_err(|_| HrError::validation("employee request could not be serialized"))?
            .as_bytes(),
    );
    let duplicate_override = registration_checks(tx, principal, request).await?;
    let (detail, replayed) =
        create_employee_core(tx, org_uuid, actor, request, &request_hash, employee_id).await?;
    if !replayed && let Some(given) = duplicate_override.as_ref() {
        record_duplicate_exception(tx, org, actor, detail.employee_id(), given).await?;
    }
    if !replayed {
        place_registration(
            tx,
            org_uuid,
            *actor.as_uuid(),
            detail.employee_id(),
            request,
        )
        .await?;
        crate::cases::open::place(
            tx,
            org_uuid,
            detail.employee_id(),
            request.hire_date.as_deref(),
            request.home_branch_id,
        )
        .await?;
    }
    let warning = same_name_same_hire_date_warning(
        tx,
        org_uuid,
        detail.employee_id(),
        &request.name,
        request.hire_date.as_deref(),
    )
    .await?;
    Ok((detail, replayed, warning))
}

/// One People & Workforce registration in the caller's transaction: authority over the
/// place, the setup-reset guard, the registration, the warnings the caller may see, and the
/// `employee.create` audit (none on a replay). Returns the employee, whether this was a
/// replay, the warnings, and the audit events.
pub async fn create_in_tx(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    principal: &Principal,
    request: &NormalizedCreateEmployeeRequest,
    employee_id: Uuid,
) -> Result<CreatedInTx, HrError> {
    let (org, actor) = (principal.org_id, principal.user_id);
    hr_reach(principal, Feature::EmployeeDirectoryManage)?;
    let place = (
        request.legal_entity_id,
        request.workplace_id,
        request.org_unit_id,
    );
    authorize_hr_place(tx, principal, Feature::EmployeeDirectoryManage, place).await?;
    crate::setup_reset::refuse_resetting(tx).await?;
    let (mut detail, replayed, hire_warning) =
        register_in_tx(tx, principal, request, employee_id).await?;
    let employee = &detail.employee;
    let mut warnings = same_name_in_unit(
        tx,
        *org.as_uuid(),
        employee.id,
        &employee.name,
        employee.org_unit_id,
    )
    .await?;
    warnings.extend(hire_warning);
    visible_warnings(tx, principal, &mut warnings).await?;
    let audits = if replayed {
        Vec::new()
    } else {
        vec![employee_create_audit(org, actor, request, &detail)?]
    };
    serve_pay(tx, principal, &mut detail).await?;
    Ok(((detail, replayed, warnings), audits))
}

/// A registration made in the caller's transaction, and its audit events.
pub type CreatedInTx = (
    (EmployeeDetailResponse, bool, Vec<EmployeeCreateWarning>),
    Vec<console_kernel_core::AuditEvent>,
);

impl HrService {
    pub async fn create_employee(
        &self,
        principal: Principal,
        command_store: PgLeaveStore,
        body: CreateEmployeeRequest,
    ) -> Result<(StatusCode, EmployeeDetailResponse), HrError> {
        hr_reach(&principal, Feature::EmployeeDirectoryManage)?;
        if body
            .hire_date
            .as_deref()
            .is_none_or(|v| v.trim().is_empty())
        {
            return Err(HrError::validation("hire_date is required"));
        }
        let request = normalize_create_employee_request(body)?;
        let org = principal.org_id;
        let actor = principal.user_id;
        let employee_id = Uuid::new_v4();
        let home_branch_id = request.home_branch_id;
        let kind = request
            .employment_type
            .as_deref()
            .map(EmploymentType::parse)
            .transpose()?;
        let facts = request.facts.clone();
        let hire_date = request
            .hire_date
            .as_deref()
            .map(parse_yyyy_mm_dd)
            .transpose()?;

        // The `employees` row is written through `ObjectKey::Employment`'s owner (the
        // canonical adapter), NOT through the leave command capability, so
        // `console_leave_definer` no longer INSERTs into `employees` for People &
        // Workforce creation. The first home-branch routing authority is established
        // post-commit by [`assign_home_branch_if_unset`], exactly like the recruiting
        // hire handshake.
        let (created, replayed, warnings) = with_audits::<_, _, HrError>(&self.pool, org, |tx| {
            Box::pin(async move { create_in_tx(tx, &principal, &request, employee_id).await })
        })
        .await?;
        let employee_id = created.employee_id();
        let pay_withheld = created
            .employment
            .as_ref()
            .map(|profile| profile.pay_withheld);
        let mut detail = if let Some(home_branch_id) = home_branch_id {
            assign_home_branch_if_unset(
                &self.pool,
                &command_store,
                org,
                employee_id,
                home_branch_id,
                actor,
                replayed,
            )
            .await?
        } else {
            created
        };
        // The read after the home branch knows no reader; the registration decided who may see the pay.
        if pay_withheld == Some(true) {
            detail.withhold_pay(true);
        }
        // Only the registration transaction checked which namesakes the creator may see.
        detail.warnings = warnings;
        detail
            .warnings
            .extend(kind.and_then(|kind| minimum_wage_warning(kind, &facts, hire_date)));
        Ok((
            if replayed {
                StatusCode::OK
            } else {
                StatusCode::CREATED
            },
            detail,
        ))
    }
}
