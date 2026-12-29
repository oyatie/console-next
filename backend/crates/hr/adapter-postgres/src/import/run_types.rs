// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the import history says of a run.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::import::rollback::job::RollbackJobStatus;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunListQuery {
    pub limit: Option<i64>,
    pub after: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RunActor {
    pub id: Uuid,
    pub name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct EmployeeImportRun {
    pub id: Uuid,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub scope_limited: bool,
    pub source_filename: String,
    pub status: String,
    pub apply_job_state: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub applied_at: Option<OffsetDateTime>,
    pub applied_by: Option<RunActor>,
    pub apply_summary: Option<Value>,
    /// Only where one run is read whole: what became of each sheet of its file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheets: Option<Value>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub rolled_back_at: Option<OffsetDateTime>,
    pub rolled_back_by: Option<RunActor>,
    pub rollback_reason_code: Option<String>,
    pub rollback_note: Option<String>,
    pub rollback: RunRollback,
    pub allowed: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct RunRollback {
    pub refusal_code: Option<&'static str>,
    pub mode: &'static str,
    #[serde(with = "time::serde::rfc3339::option")]
    pub window_until: Option<OffsetDateTime>,
    pub window_days: i64,
    pub pending_request: Option<PendingRollback>,
    pub job: Option<RollbackJobStatus>,
    /// Whose own line stayed when the run was undone; somebody else changes it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<RunActor>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PendingRollback {
    pub id: Uuid,
    pub requested_by: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Serialize)]
pub struct EmployeeImportRunPage {
    pub items: Vec<EmployeeImportRun>,
    pub next_cursor: Option<String>,
}
