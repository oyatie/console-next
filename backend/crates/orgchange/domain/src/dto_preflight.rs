// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightBlocker {
    pub code: String,
    pub label: String,
    pub dependent_kind: String,
    pub count: i64,
    /// Those of the `count` people whom the reader may open, the first few only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<PreflightPerson>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightWarning {
    pub code: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dependent_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    /// The drafter confirms having read it before submission.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub acknowledge: bool,
    /// Those of the `count` changes which the reader may open.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<PreflightOtherChange>,
}

/// Another open change a warning names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightOtherChange {
    pub id: Uuid,
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drafted_by_name: Option<String>,
    #[serde(with = "iso_date")]
    pub effective_date: Date,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightReport {
    #[serde(with = "time::serde::rfc3339")]
    pub computed_at: OffsetDateTime,
    /// True when the draft was edited after this receipt was computed.
    pub stale: bool,
    pub blockers: Vec<PreflightBlocker>,
    pub warnings: Vec<PreflightWarning>,
    pub headcount: i64,
    pub dependents_total: i64,
    /// The checks that ran and found nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passed: Vec<String>,
    /// What applying the change does besides its own ops.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<PreflightEffect>,
    /// The warnings the drafter confirmed with the submission.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub acknowledged: Vec<String>,
    /// What this check showed; a submission that sends it back goes through on nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt: Option<String>,
}

/// A person a blocker names to a reader who may open their record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightPerson {
    pub employee_id: Uuid,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employee_number: Option<String>,
}

/// One thing the rehearsed change alters; `count` is 0 where it was compared and stays the same.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightEffect {
    pub code: String,
    pub count: i64,
}

/// A step of the approval line before it exists.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedStepView {
    pub step_order: i16,
    pub role_key: String,
    /// The person the route names; absent when any holder of the role may decide.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assigned_user_name: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub due_at: OffsetDateTime,
}
