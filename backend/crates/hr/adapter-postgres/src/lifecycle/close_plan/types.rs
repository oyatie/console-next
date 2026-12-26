//! The wire of a workplace close plan (`/api/v1/workplaces/{id}/close-plan`).

use std::collections::BTreeSet;

use console_entity_adapter_postgres::PgEntityError;
use console_entity_adapter_postgres::workplace_close_plan::{ClosePerson, CloseScope, ScopeUnit};
use console_kernel_core::ErrorKind;
use console_ontology_canonical_adapter_postgres::employment::EMPLOYMENT_FREEZE_DOMAINS;
use console_platform_db::{PERIOD_LOCKED, locked_period};
use http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use crate::HrError;
use crate::lifecycle::group_transfer::GroupTransferRequest;

/// What happens to one person on the closure date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PersonAction {
    /// Transfer to a department (or workplace unit) of another open workplace
    /// of the same legal entity.
    Transfer,
    /// Exit: an exit case with last working day = the day before the closure date.
    Exit,
    /// Group transfer to a department at another legal entity's open
    /// workplace, with the person's consent and continuity: recorded when the
    /// plan is, effective on the closure date.
    GroupTransfer,
}

/// What happens to one department directly under the workplace (its sub-departments go with it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UnitAction {
    /// Moved under another open workplace's unit or one of its departments.
    Move,
    /// Abolished, once nobody is placed in it.
    Dissolve,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersonLine {
    pub employee_id: Uuid,
    pub action: PersonAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_org_unit_id: Option<Uuid>,
    /// EXIT: a BW-07 `exit_reason` code (`CLOSURE` business closure by default,
    /// or `INSOLVENCY` insolvency).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_reason_code: Option<String>,
    /// GROUP_TRANSFER: the receiving workplace (`to_org_unit_id` sits at it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_workplace_id: Option<Uuid>,
    /// GROUP_TRANSFER: the consent and continuity, as a single group transfer takes them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_transfer: Option<GroupTransferRequest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnitLine {
    pub org_unit_id: Uuid,
    pub action: UnitAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_parent_id: Option<Uuid>,
}

/// `POST /api/v1/workplaces/{workplaceId}/close-plan`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkplaceClosePlanRequest {
    pub closed_on: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    #[serde(default)]
    pub people: Vec<PersonLine>,
    #[serde(default)]
    pub units: Vec<UnitLine>,
}

/// An open exit case of someone still at the workplace (company-52).
#[derive(Debug, Clone, Serialize)]
pub struct OpenExitCase {
    pub employee_id: Uuid,
    pub case_id: Uuid,
    pub status: String,
    pub effective_exit_date: String,
}

/// One job, with its lines.
#[derive(Debug, Clone, Serialize)]
pub struct CloseJob {
    pub id: Uuid,
    pub workplace_id: Uuid,
    pub closed_on: String,
    pub reason_code: Option<String>,
    pub state: String,
    pub failure: Option<Value>,
    pub created_at: String,
    pub settled_at: Option<String>,
    pub lines: Vec<JobLine>,
}

#[derive(Debug, Clone, Serialize)]
pub struct JobLine {
    pub employee_id: Option<Uuid>,
    pub org_unit_id: Option<Uuid>,
    pub action: String,
    pub target_unit_id: Option<Uuid>,
    pub target_workplace_id: Option<Uuid>,
    pub exit_reason_code: Option<String>,
    pub exit_case_id: Option<Uuid>,
    pub lifecycle_event_id: Option<Uuid>,
    pub done: bool,
}

/// `GET /api/v1/workplaces/{workplaceId}/close-plan`: everything the plan
/// sheet needs, and the open (or last) job.
#[derive(Debug, Clone, Serialize)]
pub struct WorkplaceClosePlanView {
    #[serde(flatten)]
    pub scope: CloseScope,
    pub people: Vec<ClosePerson>,
    pub units: Vec<ScopeUnit>,
    pub exit_cases: Vec<OpenExitCase>,
    pub job: Option<CloseJob>,
}

/// An entity refusal on the HR wire: same status, code and message; its
/// fields and remedy as `refusals`.
pub(crate) fn entity_error(error: PgEntityError) -> HrError {
    match error {
        PgEntityError::Refused(r) => HrError {
            errors: None,
            status: match r.kind {
                ErrorKind::Validation => StatusCode::UNPROCESSABLE_ENTITY,
                ErrorKind::NotFound => StatusCode::NOT_FOUND,
                ErrorKind::Forbidden => StatusCode::FORBIDDEN,
                ErrorKind::Conflict | ErrorKind::InvalidTransition => StatusCode::CONFLICT,
                ErrorKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
                ErrorKind::Internal => StatusCode::INTERNAL_SERVER_ERROR,
            },
            code: r.code,
            message: r.message,
            refusals: (!r.fields.is_empty() || r.remedy.is_some())
                .then(|| json!([{ "fields": r.fields.iter().map(|f| json!({ "field": f.field, "code": f.code })).collect::<Vec<_>>(), "remedy": r.remedy }])).map(Box::new),
        },
        PgEntityError::Db(error) => {
            tracing::error!(%error, "workplace close: entity store fault");
            HrError::internal("internal server error")
        }
    }
}

/// 422 naming every line (or missing line) that refused, nothing written.
pub(crate) fn plan_refused(code: &'static str, refusals: Vec<Value>) -> HrError {
    HrError {
        errors: None,
        status: StatusCode::UNPROCESSABLE_ENTITY,
        code,
        message: format!(
            "{} lines of the close plan cannot be applied; nothing was changed",
            refusals.len()
        ),
        refusals: Some(Box::new(Value::Array(refusals))),
    }
}

/// The locked payroll and accounting periods that hold one of `days`. Each is one refusal without a
/// person, with the first of the days it holds: it stands for everybody whose employment changes then.
pub(super) async fn locked_periods(
    tx: &mut Transaction<'_, Postgres>,
    days: &BTreeSet<Date>,
) -> Result<Vec<Value>, HrError> {
    let mut locked = Vec::new();
    for domain in EMPLOYMENT_FREEZE_DOMAINS {
        for day in days {
            if let Some((lock, from, to)) = locked_period(tx, domain, *day).await? {
                if !locked.iter().any(|l: &Value| l["lock_id"] == json!(lock)) {
                    locked.push(json!({ "code": PERIOD_LOCKED, "day": day.to_string(), "domain": domain.as_str(),
                        "lock_id": lock, "period_start": from.to_string(), "period_end": to.to_string() }));
                }
            }
        }
    }
    Ok(locked)
}

pub(crate) fn conflict(code: &'static str, message: &str) -> HrError {
    HrError {
        errors: None,
        status: StatusCode::CONFLICT,
        code,
        message: message.to_owned(),
        refusals: None,
    }
}

/// 422 on one request field (`closed_on`).
pub(crate) fn field(name: &str, code: &'static str) -> HrError {
    HrError {
        errors: None,
        status: http::StatusCode::UNPROCESSABLE_ENTITY,
        code,
        message: format!("{name}: {code}"),
        refusals: Some(Box::new(json!([{ "field": name, "code": code }]))),
    }
}
