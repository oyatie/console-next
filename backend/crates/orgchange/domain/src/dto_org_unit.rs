// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::*;

// ---------------------------------------------------------------------------
// OrgUnit read model (GET /api/v1/org-units)
// ---------------------------------------------------------------------------

/// Wire kind of an org-tree node: the Company root plus the OrgUnit kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrgTreeNodeKind {
    Company,
    Site,
    Department,
}

impl From<OrgUnitKind> for OrgTreeNodeKind {
    fn from(kind: OrgUnitKind) -> Self {
        match kind {
            OrgUnitKind::Site => Self::Site,
            OrgUnitKind::Department => Self::Department,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrgUnitStatus {
    Active,
    Dissolved,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrgUnitHeadView {
    pub id: Uuid,
    pub kind: OrgTreeNodeKind,
    pub name: String,
    pub parent_id: Option<Uuid>,
    pub status: OrgUnitStatus,
    #[serde(with = "iso_date")]
    pub effective_from: Date,
    /// ACTIVE employees bound to this unit (not rolled up from children).
    pub headcount: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrgUnitListView {
    /// Cedar draft decisions for the current actor, projected for destination pickers.
    pub draftable_ids: Vec<Uuid>,
    /// The Company root first, then every Site/Department head.
    pub items: Vec<OrgUnitHeadView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrgUnitRevisionView {
    pub version: i64,
    pub name: String,
    pub parent_id: Option<Uuid>,
    pub status: OrgUnitStatus,
    #[serde(with = "iso_date")]
    pub effective_from: Date,
    pub actor_id: Uuid,
    /// The actor's display name within the tenant; null when unknown.
    pub actor_name: Option<String>,
    pub actor_kind: Option<String>,
    pub command_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// The unit's code in this revision (UX-R2 org-17: a code change is a history line).
    pub code: Option<String>,
    /// The department head in this revision, and their name (a head change is a
    /// history line).
    pub head_employee_id: Option<Uuid>,
    pub head_name: Option<String>,
    /// The unit a dissolved one was merged into (merge, org-07).
    pub merged_into: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrgUnitMemberView {
    pub employee_id: Uuid,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(with = "iso_date::option", skip_serializing_if = "Option::is_none")]
    pub since: Option<Date>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrgUnitMembersView {
    pub headcount: i64,
    /// Active members, name order, capped at 200.
    pub items: Vec<OrgUnitMemberView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrgUnitDetailView {
    #[serde(flatten)]
    pub head: OrgUnitHeadView,
    /// Newest first.
    pub revisions: Vec<OrgUnitRevisionView>,
    pub members: OrgUnitMembersView,
}
