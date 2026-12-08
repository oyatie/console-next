// SPDX-License-Identifier: LicenseRef-Proprietary
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Closed set for the balance roster's urgency/promotion bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeaveBalanceTone {
    /// Normal balance.
    Ok,
    /// Mostly unused balance that should be promoted for statutory use.
    Promote,
    /// Nearly exhausted balance.
    Low,
}

/// One employee's balance row (annual leave status per employee). `left` is derived here so the
/// client never recomputes it. `tone` mirrors the ok/promote/low bucketing so the bar color and
/// promotion flag come from the backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeaveBalanceView {
    pub employee_id: Uuid,
    pub name: String,
    pub team: Option<String>,
    pub grant: f64,
    pub used: f64,
    pub left: f64,
    /// `low` (mostly used), `promote` (mostly unused -> promotion target), or `ok`.
    pub tone: LeaveBalanceTone,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_user_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeaveBalancePage {
    pub items: Vec<LeaveBalanceView>,
}
