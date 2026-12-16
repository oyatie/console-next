// SPDX-License-Identifier: LicenseRef-Proprietary
//! The rescind request and outcome: the body of `POST …/rescind` (one event)
//! and of the batch rescind, and what either returns.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::types::EmployeeLifecycleEventResponse;

/// Body of `POST …/lifecycle-events/{event_id}/rescind` and of the batch rescind.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RescindLifecycleEventRequest {
    /// A `lifecycle_cancel` code; required after go-live, blank (or null) in SETUP.
    #[serde(default, deserialize_with = "blank_if_null")]
    pub reason_code: String,
    #[serde(default)]
    pub note: Option<String>,
    /// False (the default) previews `cascades` and writes nothing.
    #[serde(default)]
    pub confirm_cascades: bool,
}

#[derive(Debug, Serialize)]
pub struct RescindOutcome {
    /// The employee's SCHEDULED events, re-validated against the restored
    /// head when the rescission runs (a conflict then refuses it).
    pub cascades: Vec<Value>,
    /// The RESCIND row, once confirmed.
    pub rescinded: Option<EmployeeLifecycleEventResponse>,
}

/// A null reason is a blank one: clients send null for an optional field.
pub(super) fn blank_if_null<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Option::<String>::deserialize(d).map(Option::unwrap_or_default)
}
