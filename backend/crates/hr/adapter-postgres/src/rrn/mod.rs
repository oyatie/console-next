//! IMPORT-2 (decisions #25): one employee's resident registration number as
//! HR reads it — masked by default (`GET`), the full number only with a
//! reason code from the `rrn_reveal` domain, and every read in the access log.
//! Opening the sealed value takes the shell's vault; without one the reveal is
//! 503, never a fallback.

pub mod backfill;
mod birth_date;
pub mod census;
pub(crate) mod govern;
pub(crate) mod record;
pub mod reseal;
mod reseal_staged;
mod reveal;
use console_hr_domain::{import::rrn_value::RrnVault, profile::mask};
use console_kernel_core::KernelError;
use console_platform_auth::{MobilePasskeyStepUpEnvelope, PasskeyService};
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
pub use govern::reveal_binding;
pub use record::{RrnRecordRequest, record_binding};
pub use reveal::{FieldRevealRequest, FieldRevealed, RevealField};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Postgres;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::authz::{authorize_hr_person, hr_reach};
use crate::directory::access_log::{DirectoryAccess, access_event, actor_employee_id};
use crate::{HrError, HrService};

#[derive(Debug, Serialize)]
pub struct RrnStatus {
    pub employee_id: Uuid,
    pub recorded: bool,
    pub can_record: bool,
    /// The actor may correct the number on record (a fresh PII_RECORD passkey still applies).
    pub can_correct: bool,
    /// The display policy mask, independent of the legacy stored column.
    pub masked: Option<String>,
    /// `IMPORT` or `FORM`.
    pub source: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub recorded_at: Option<OffsetDateTime>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RrnRevealRequest {
    pub reason_code: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub step_up: Option<MobilePasskeyStepUpEnvelope>,
}

#[derive(Serialize)]
pub struct RrnRevealed {
    pub employee_id: Uuid,
    /// `900101-1234567`.
    pub rrn: String,
    pub display_seconds: i64,
}

impl std::fmt::Debug for RrnRevealed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RrnRevealed({})", self.employee_id)
    }
}

async fn require_employee(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    id: Uuid,
) -> Result<(), HrError> {
    let found: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM employees WHERE org_id = $1 AND id = $2)")
            .bind(org)
            .bind(id)
            .fetch_one(tx.as_mut())
            .await?;
    if found {
        Ok(())
    } else {
        Err(HrError::from_kernel(KernelError::not_found(
            "employee was not found in this organization",
        )))
    }
}

pub(crate) fn unavailable() -> HrError {
    HrError {
        errors: None,
        status: http::StatusCode::SERVICE_UNAVAILABLE,
        code: "rrn_vault_unavailable",
        message: "resident registration numbers cannot be opened on this server".to_owned(),
        refusals: None,
    }
}

impl HrService {
    /// The masked resident registration number of an employee (access log: a detail read).
    pub async fn rrn_status(
        &self,
        principal: Principal,
        employee_id: Uuid,
    ) -> Result<RrnStatus, HrError> {
        hr_reach(&principal, Feature::EmployeeDirectoryManage)?;
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                authorize_hr_person(tx, &principal, Feature::EmployeeDirectoryManage, employee_id).await?;
                require_employee(tx, org_uuid, employee_id).await?;
                let row: Option<(String, String, OffsetDateTime)> = sqlx::query_as(
                    "SELECT masked, source, recorded_at FROM employee_rrn WHERE org_id = $1 AND employee_id = $2",
                )
                .bind(org_uuid)
                .bind(employee_id)
                .fetch_optional(tx.as_mut())
                .await?;
                let me = actor_employee_id(tx, &principal).await?;
                let event = access_event(&principal, DirectoryAccess::Detail, &[employee_id], me, json!({ "view": "rrn_masked" }))?;
                let manages = record::directory(tx, &principal).await?;
                let status = RrnStatus {
                    employee_id,
                    recorded: row.is_some(),
                    can_record: row.is_none() && manages,
                    can_correct: row.is_some()
                        && manages
                        && crate::corrections::in_setup(tx, *org.as_uuid()).await?,
                    masked: row.as_ref().map(|_| mask::rrn()),
                    source: row.as_ref().map(|r| r.1.clone()),
                    recorded_at: row.map(|r| r.2),
                };
                Ok((status, vec![event]))
            })
        })
        .await
    }

    /// The full resident registration number, with a reason code; the access
    /// log row names the code.
    ///
    /// # Errors
    /// 403 without org-wide `employee_directory_manage`; 400/422 for a reason
    /// code outside `rrn_reveal`; 404 when no number is recorded; 503 when
    /// the server has no vault.
    pub async fn rrn_reveal(
        &self,
        principal: Principal,
        employee_id: Uuid,
        request: RrnRevealRequest,
        vault: Option<&dyn RrnVault>,
        passkeys: Option<&PasskeyService>,
    ) -> Result<RrnRevealed, HrError> {
        let result = self
            .reveal_field(
                principal,
                employee_id,
                FieldRevealRequest {
                    field: RevealField::Rrn,
                    reason_code: request.reason_code,
                    note: request.note,
                    step_up: request.step_up,
                },
                vault,
                passkeys,
            )
            .await?;
        Ok(RrnRevealed {
            employee_id,
            rrn: result
                .value
                .as_str()
                .ok_or_else(|| HrError::internal("invalid RRN response"))?
                .to_owned(),
            display_seconds: result.display_seconds,
        })
    }
}

/// A correction that names no identity type keeps the person's own while it still pairs with the new
/// number: the 7th digit alone reads a domestic residence holder as a foreigner.
pub(crate) async fn kept_id_type(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    rrn: &console_hr_domain::import::rrn_value::Rrn,
) -> Result<Option<console_hr_domain::profile::enums::IdType>, HrError> {
    use console_hr_domain::profile::{enums::IdType, identity::validate_id_pair};
    let stored: Option<String> =
        sqlx::query_scalar("SELECT id_type FROM employees WHERE org_id = $1 AND id = $2")
            .bind(org)
            .bind(employee)
            .fetch_optional(tx.as_mut())
            .await?
            .flatten();
    Ok(stored.and_then(|t| IdType::parse(&t).ok()).filter(|t| {
        *t != IdType::NotIssued
            && validate_id_pair(
                Some(*t),
                Some(rrn.seventh_digit()),
                rrn.passes_mod11(),
                None,
            )
            .is_ok()
    }))
}

/// The reasons a correction may give: the list the web offers, and the setup reason.
const CORRECTION_REASONS: [&str; 6] = [
    crate::corrections::SETUP_REASON,
    "INPUT_ERROR",
    "SOURCE_MISMATCH",
    "IMPORTED_WRONG",
    "SELF_REQUEST",
    "OTHER",
];

fn setup_only() -> HrError {
    govern::refused(
        http::StatusCode::CONFLICT,
        "rrn_correction_setup_only",
        "a recorded number is corrected here only while the tenant sets up",
    )
}

/// What a correction may do and why: only during setup (after go-live a number change would need
/// the second-person path, whose pending request cannot hold a number), never on the actor's own
/// record, with a listed reason (blank records the setup reason) and a note holding no number.
pub(crate) async fn correction_terms(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
    (reason, note): (Option<&str>, Option<&str>),
) -> Result<(String, Option<String>), HrError> {
    if !crate::corrections::in_setup(tx, *principal.org_id.as_uuid()).await? {
        return Err(setup_only());
    }
    let (org, actor) = (principal.org_id, principal.user_id);
    crate::own_record::own_record_guard(tx, org, actor, employee, Feature::EmployeeDirectoryManage)
        .await?;
    let reason = match reason.map(str::trim).filter(|r| !r.is_empty()) {
        None => crate::corrections::SETUP_REASON.to_owned(),
        Some(r) if CORRECTION_REASONS.contains(&r) => r.to_owned(),
        Some(_) => {
            return Err(govern::refused(
                http::StatusCode::UNPROCESSABLE_ENTITY,
                "reason_code_invalid",
                "the reason is not one of the listed correction reasons",
            ));
        }
    };
    let note = crate::requests::note(note)?;
    if note
        .as_deref()
        .is_some_and(console_hr_domain::import::rrn::is_rrn_value)
    {
        return Err(govern::refused(
            http::StatusCode::UNPROCESSABLE_ENTITY,
            "note_holds_rrn",
            "the note must not hold a registration number",
        ));
    }
    Ok((reason, note))
}

/// The person can still take a number: their personal data is not destroyed, and the row is held
/// FOR SHARE so a setup delete waits for this write. A correction re-reads the phase here too.
pub(crate) async fn writable_subject(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    correcting: bool,
) -> Result<(), HrError> {
    let live: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM employees WHERE org_id = $1 AND id = $2 AND pii_destroyed_at IS NULL \
         FOR SHARE",
    )
    .bind(org)
    .bind(employee)
    .fetch_optional(tx.as_mut())
    .await?;
    if live.is_none() {
        return Err(HrError::from_kernel(KernelError::not_found(
            "employee was not found in this organization",
        )));
    }
    if correcting && !crate::corrections::in_setup(tx, org).await? {
        return Err(setup_only());
    }
    Ok(())
}
