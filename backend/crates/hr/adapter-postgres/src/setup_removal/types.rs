// SPDX-License-Identifier: LicenseRef-Proprietary
//! The setup removal's wire types.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The place: exactly one of the three ids.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupRemovalPlace {
    pub org_unit_id: Option<Uuid>,
    pub workplace_id: Option<Uuid>,
    pub legal_entity_id: Option<Uuid>,
}

/// `POST /employees/setup-removals`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupRemovalRequest {
    pub org_unit_id: Option<Uuid>,
    pub workplace_id: Option<Uuid>,
    pub legal_entity_id: Option<Uuid>,
    /// The department's version as read (a department only).
    pub expected_version: Option<i32>,
    /// How many people the dialog said the removal touches.
    pub people: i64,
    /// Move a workplace's or legal entity's people here.
    pub move_to_workplace_id: Option<Uuid>,
    /// Cancel their registrations instead.
    #[serde(default)]
    pub cancel_registrations: bool,
    /// Ignored, and accepted for older clients: before go-live the company's own register is
    /// the register of record, so nothing is asked about it.
    #[serde(default)]
    pub register_kept: bool,
}

/// `GET /employees/setup-removals`: what the dialog says before anything is removed.
#[derive(Debug, Clone, Serialize)]
pub struct SetupRemovalPeople {
    pub people: i64,
    /// Former people inside the worker register period: cancelling them asks the tenant to
    /// confirm it keeps the original register.
    pub former_in_register: i64,
    /// Transfers scheduled into a department the removal ends (refused while any).
    pub scheduled_in: i64,
}

/// What the removal did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SetupRemovalReceipt {
    pub unplaced: i64,
    pub moved: i64,
    pub cancelled: i64,
}
