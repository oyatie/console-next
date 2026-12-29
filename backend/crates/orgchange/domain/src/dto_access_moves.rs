// SPDX-License-Identifier: LicenseRef-Proprietary
//! What becomes of the access given on the departments a change closes.
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AccessPlaceKind {
    LegalEntity,
    Workplace,
    Department,
}

/// Where access moves to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccessPlace {
    pub kind: AccessPlaceKind,
    pub node_id: Uuid,
}

/// One choice as sent; `to` absent or null ends the access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccessMoveChoice {
    pub grant_id: Uuid,
    #[serde(default)]
    pub to: Option<AccessPlace>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AccessMoveState {
    /// Nobody chose yet.
    Undecided,
    /// Chosen by somebody who may not decide it.
    Asked,
    Ends,
    Moves,
    /// The department closed and the access with it.
    Ended,
    Moved,
    /// The access ended and its move was not made; it waits for a decision.
    NotMoved,
}

impl AccessMoveState {
    /// Whether somebody who manages access still has to decide.
    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Undecided | Self::Asked | Self::NotMoved)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessPlaceView {
    #[serde(flatten)]
    pub place: AccessPlace,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessMoveView {
    pub grant_id: Uuid,
    pub state: AccessMoveState,
    /// Why the access was not moved, or ended by itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub account_id: Uuid,
    /// Null for a reader who is shown no names on the change.
    pub account_name: Option<String>,
    pub role_name: String,
    pub unit_id: Uuid,
    pub unit_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<AccessPlaceView>,
    /// Where the department's people go, else what it stood under.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggested: Option<AccessPlaceView>,
    /// The viewer may decide this one now.
    pub may_choose: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccessMoves {
    /// The version of the change these belong to.
    pub version: String,
    pub moves: Vec<AccessMoveView>,
}

/// What happens to one person's access when the change applies, for whoever decides on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccessMoveFact {
    pub state: AccessMoveState,
    /// Why it was not moved, or ended by itself.
    pub code: Option<String>,
    pub account_name: Option<String>,
    pub role_name: String,
    pub unit_name: String,
    pub to_name: Option<String>,
}
