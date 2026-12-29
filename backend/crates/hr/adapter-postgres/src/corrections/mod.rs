//! BW-18 employee master-data corrections and identity resolution.
//! Lane PEOPLE-A.
//!
//! `employees` writes go through the Employment owner
//! (`console_ontology_canonical_adapter_postgres::employee_correction`); this
//! module locks, compares versions, decides the path and writes the ledger.

pub mod apply;
pub(crate) mod catalog;
mod fields;
mod head;
mod hire_follow;
mod id_type;
pub mod identity;
mod ledger;
pub mod merge;
mod number_conflict;
pub mod patch;
mod profile;
pub mod read;
mod read_access;
mod write;

use console_hr_domain::corrections::{
    CorrectionRoute, HighRiskPath, correction_route, high_risk_path,
};
use http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::HrError;
use crate::requests::{ChangeRequestResponse, reason_code};

pub use apply::apply_requested_correction_in_tx;
pub(crate) use fields::normalize_value;
pub(crate) use head::{LockedEmployee, lock_employee, read_employee};
pub(crate) use ledger::{ledger_other_records, ledger_value};
pub(crate) use profile::{PROFILE_FIELDS, update_in_tx as update_profile_in_tx};
pub(crate) use read_access::only_in_register;
pub(crate) use write::{FieldValue, LedgerMeta, apply_fields_in_tx, check_against_record};

/// Whether the tenant is in SETUP, where an admin's correction applies as entered: every
/// field now, with no second person, step-up or review flag (owner: nothing governs before
/// go-live). Read `FOR SHARE` so a concurrent go-live waits for this write.
/// Refused (409 `setup_resetting`) while the tenant starts over.
pub(crate) async fn in_setup(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: Uuid,
) -> Result<bool, HrError> {
    let phase: Option<String> =
        sqlx::query_scalar("SELECT phase FROM tenant_phase WHERE org_id = $1 FOR SHARE")
            .bind(org)
            .fetch_optional(tx.as_mut())
            .await?;
    crate::setup_reset::resetting_now(tx).await?;
    Ok(console_kernel_core::TenantPhase::from_db(phase.as_deref())
        == console_kernel_core::TenantPhase::Setup)
}

/// The reason the server records for an edit sent without one during SETUP (owner: setup asks
/// no reason). After go-live a reason is still required.
pub const SETUP_REASON: &str = "SETUP_ENTRY";

/// The reason recorded for a change that names none because every field it fills was
/// empty: nothing is corrected, so nobody is asked why.
pub const FIRST_RECORD_REASON: &str = "FIRST_RECORD";

/// The reason as sent; blank only during SETUP, which records [`SETUP_REASON`].
pub(crate) fn reason_in_phase(raw: &str, setup: bool) -> Result<String, HrError> {
    if setup && raw.trim().is_empty() {
        return Ok(SETUP_REASON.to_owned());
    }
    reason_code(raw, "reason_code")
}

impl crate::HrService {
    /// The pool, for the REST caller that computes the [`SecondPersonContext`]
    /// this module takes as input (identity's fact, resolved settings).
    #[must_use]
    pub const fn pool(&self) -> &sqlx::PgPool {
        &self.pool
    }
}

/// The second-person facts of a correction, by field: another pay is approved by somebody who may change
/// it too, everything else by any other holder of the staff record.
#[derive(Debug, Clone)]
pub struct CorrectionHolders {
    pub record: SecondPersonContext,
    pub pay: SecondPersonContext,
    /// By company with a sensitive pay group, for the pay of somebody whom that group may hold.
    pub sensitive_pay: HashMap<Uuid, SecondPersonContext>,
}

impl From<SecondPersonContext> for CorrectionHolders {
    fn from(record: SecondPersonContext) -> Self {
        Self {
            record,
            pay: record,
            sensitive_pay: HashMap::new(),
        }
    }
}

impl CorrectionHolders {
    /// The facts for `field` of somebody whose pay is sensitive in `company`, if it is.
    pub(crate) fn of(&self, field: &str, company: Option<Uuid>) -> SecondPersonContext {
        if !crate::pay_right::is_pay_field(field) {
            return self.record;
        }
        company
            .and_then(|company| self.sensitive_pay.get(&company).copied())
            .unwrap_or(self.pay)
    }
}

/// The BW-29 second-person facts for an org-wide HR act, computed by the
/// caller (identity's D0.2 count, the resolved `authz.sole_holder.mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecondPersonContext {
    /// Eligible holders other than the actor.
    pub other_eligible_holders: u64,
    /// `authz.sole_holder.mode = refuse`.
    pub sole_holder_refuse: bool,
    /// `approval.policy.<class> = route` for this act, as configured: the write
    /// reads the setup phase itself ([`Self::as_of_write`] or `in_setup`).
    /// `false` (`none`): no second person; the actor applies it after the
    /// sole holder's step-up, flagged for review.
    pub routed: bool,
}

impl SecondPersonContext {
    /// The high-risk path these facts give (`None`: refused).
    #[must_use]
    pub const fn path(&self) -> Option<HighRiskPath> {
        high_risk_path(
            self.other_eligible_holders,
            self.sole_holder_refuse,
            self.routed,
        )
    }
    /// These facts as of the write's own transaction. Setup has no approvals, so nothing routes:
    /// the act applies after its step-up, flagged for review. The phase is read under a share
    /// lock, so a go-live racing the write waits for it.
    pub(crate) async fn as_of_write(
        self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        org: Uuid,
    ) -> Result<Self, HrError> {
        Ok(if in_setup(tx, org).await? {
            Self {
                routed: false,
                ..self
            }
        } else {
            self
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorrectEmployeeRequest {
    /// The employee's `updated_at` as last read (RFC 3339).
    pub expected_updated_at: String,
    pub changes: Map<String, Value>,
    /// Required after go-live unless every field was empty ([`FIRST_RECORD_REASON`]);
    /// during SETUP it may be left out ([`SETUP_REASON`]).
    #[serde(default)]
    pub reason_code: String,
    #[serde(default)]
    pub note: Option<String>,
    /// A sole holder's high-risk correction: a step-up bound to this employee
    /// and [`patch::correction_payload`] of `changes` (decisions #7 case B).
    #[serde(default)]
    pub step_up: Option<console_platform_auth::MobilePasskeyStepUpEnvelope>,
}

#[derive(Debug, Serialize)]
pub struct CorrectionOutcome {
    pub employee_id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    /// Fields changed now.
    pub applied: Vec<String>,
    /// A sole holder applied a high-risk field: reviewed after the fact.
    pub review_required: bool,
    /// High-risk fields waiting for a second person (BW-17 request).
    pub pending_request: Option<ChangeRequestResponse>,
}

pub(crate) fn refusal(
    status: StatusCode,
    code: &'static str,
    message: impl Into<String>,
) -> HrError {
    HrError {
        errors: None,
        status,
        code,
        message: message.into(),
        refusals: None,
    }
}

/// The route of `field`, refusing one that cannot be corrected yet (409) so no
/// request is ever filed that could not be applied.
pub fn route_or_refuse(field: &str) -> Result<CorrectionRoute, HrError> {
    match correction_route(field)? {
        CorrectionRoute::Unavailable(why) => Err(refusal(
            StatusCode::CONFLICT,
            "employee_correction_unavailable",
            format!("{field}: {why}"),
        )),
        route => Ok(route),
    }
}

/// The normalized field value and its route before the employee record is read.
pub(crate) struct CheckedChange {
    pub value: FieldValue,
    pub route: CorrectionRoute,
}

pub(crate) fn check_change(field: &str, value: &Value) -> Result<CheckedChange, HrError> {
    // Route first: a field that cannot be corrected is 409, not a shape error.
    let route = route_or_refuse(field)?;
    Ok(CheckedChange {
        value: (field.to_owned(), normalize_value(field, value)?),
        route,
    })
}
