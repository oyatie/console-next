//! BW-17 change requests: create, list, decide and the assignee's
//! action-inbox page. Lane PEOPLE-A.

pub mod cedar;
pub mod counts;
pub mod create;
pub mod decide;
pub mod done;
pub mod inbox;
pub mod read;

use console_hr_domain::profile::mask::RevealField;
use http::StatusCode;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::HrError;
use crate::pay_right::is_pay_field;

/// Convert the domain's class name at the settings boundary; unknown keys fail closed.
pub fn approval_class(
    kind: console_hr_domain::requests::ChangeRequestKind,
) -> Result<Option<console_settings_domain::SettingKey>, HrError> {
    console_hr_domain::requests::approval_class(kind)
        .map(str::parse)
        .transpose()
        .map_err(|_| HrError::internal("unregistered HR approval class"))
}

/// The only assignee role today: org-wide employee-directory managers (HR).
pub const ASSIGNEE_ROLE_HR: &str = "HR";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateChangeRequest {
    #[serde(deserialize_with = "deserialize_enum_22")]
    pub kind: String,
    #[serde(deserialize_with = "deserialize_enum_23")]
    pub subject_type: String,
    pub subject_id: Uuid,
    /// PROFILE_CORRECTION: `{ "changes": { <field>: <value> }, "expected_updated_at"? }`.
    #[serde(default)]
    pub payload: Option<Value>,
    pub reason_code: String,
    #[serde(default)]
    pub note: Option<String>,
    /// One named HR person; otherwise any HR person may take it.
    #[serde(default)]
    pub assignee_user_id: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecideChangeRequest {
    /// `APPLY`, `DECLINE` (a second person) or `WITHDRAW` (the requester).
    #[serde(deserialize_with = "deserialize_enum_24")]
    pub decision: String,
    pub reason_code: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ChangeRequestListQuery {
    pub id: Option<Uuid>,
    /// `me`: named to the caller; `role`: open to any HR person. HR only.
    pub assignee: Option<String>,
    /// `me`: only the requests the caller filed (its "Waiting").
    pub requester: Option<String>,
    pub status: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct ChangeRequestResponse {
    pub id: Uuid,
    pub kind: String,
    pub subject_type: String,
    pub subject_id: Uuid,
    pub subject_name: Option<String>,
    pub subject_number: Option<String>,
    /// The stored payload, which an apply reads; it is served with `changes` masked.
    #[serde(serialize_with = "served_payload")]
    pub payload: Value,
    pub reason_code: String,
    pub note: Option<String>,
    pub requested_by: Uuid,
    pub assignee_role: String,
    pub assignee_user_id: Option<Uuid>,
    pub status: String,
    /// Current actor meets row-level apply/decline eligibility. The command rechecks its own policy.
    pub can_review: bool,
    /// OTHER requests are reviewed after the fact (the "Other" path).
    pub review_required: bool,
    pub decided_by: Option<Uuid>,
    pub decision_reason_code: Option<String>,
    pub decision_note: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub decided_at: Option<OffsetDateTime>,
}

impl ChangeRequestResponse {
    /// Leaves out the pay asked for, and the notes, which may name it: a reviewer without the payroll
    /// right neither reads nor decides it.
    pub(crate) fn withhold_pay(&mut self) {
        self.can_review = false;
        (self.note, self.decision_note) = (None, None);
        if let Some(changes) = (self.payload.get_mut("changes")).and_then(Value::as_object_mut) {
            for (field, value) in changes.iter_mut() {
                if is_pay_field(field) {
                    *value = Value::Null;
                }
            }
        }
    }
}

/// A request names a value the reveal governs only by its mask: once applied it is the record.
fn served_payload<S: Serializer>(payload: &Value, serializer: S) -> Result<S::Ok, S::Error> {
    let mut payload = payload.clone();
    if let Some(changes) = payload.get_mut("changes").and_then(Value::as_object_mut) {
        for (field, value) in changes.iter_mut() {
            if let Some(reveal) = RevealField::from_column(field).filter(|_| !value.is_null()) {
                let text = value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned);
                *value = Value::String(reveal.masked(&text));
            }
        }
    }
    payload.serialize(serializer)
}

#[derive(Debug, Serialize)]
pub struct ChangeRequestPage {
    pub items: Vec<ChangeRequestResponse>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

fn refusal(status: StatusCode, code: &'static str, message: &str) -> HrError {
    HrError {
        errors: None,
        status,
        code,
        message: message.to_owned(),
        refusals: None,
    }
}

/// Trimmed reason code, 1..=100 characters (the column CHECK).
pub(crate) fn reason_code(raw: &str, field: &str) -> Result<String, HrError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 100 {
        return Err(HrError::validation(format!(
            "{field} must be 1 to 100 characters"
        )));
    }
    Ok(trimmed.to_owned())
}

/// Optional note: blank is absent, at most 1000 characters (the column CHECK).
pub(crate) fn note(raw: Option<&str>) -> Result<Option<String>, HrError> {
    match raw.map(str::trim).filter(|note| !note.is_empty()) {
        Some(note) if note.chars().count() > 1000 => {
            Err(HrError::validation("note must be at most 1000 characters"))
        }
        other => Ok(other.map(str::to_owned)),
    }
}

fn deserialize_enum_22<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    console_kernel_core::validation::deserialize_enum_string(
        deserializer,
        &[
            "PROFILE_CORRECTION",
            "IDENTITY_REVIEW",
            "ACCESS_REQUEST",
            "SCOPE_ACTION",
            "OTHER",
            "ACCESS_EXPLANATION",
            "POLICY_QUESTION",
        ],
    )
}

fn deserialize_enum_23<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    console_kernel_core::validation::deserialize_enum_string(
        deserializer,
        &["EMPLOYEE", "USER_ACCOUNT", "BRANCH", "ORGANIZATION"],
    )
}

fn deserialize_enum_24<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    console_kernel_core::validation::deserialize_enum_string(
        deserializer,
        &["APPLY", "DECLINE", "WITHDRAW"],
    )
}
