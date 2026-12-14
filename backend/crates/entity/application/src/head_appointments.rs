// SPDX-License-Identifier: LicenseRef-Proprietary
//! Wire DTOs and commands for dated head appointments across org units and workplaces.

use console_entity_domain::head_appointments::{HeadRole, HeadTargetKind};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Compact active head appointment entry embedded on org-structure and workplace nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrgUnitHeadAppointmentRef {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub employee_name: Option<String>,
    pub head_role: HeadRole,
    #[serde(with = "crate::iso_date")]
    pub valid_from: time::Date,
    #[serde(with = "crate::iso_date::option")]
    pub valid_to: Option<time::Date>,
    pub acting_for_appointment_id: Option<Uuid>,
    pub concurrent: bool,
}

/// Full dated head appointment record returned by appointment list and mutation endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OrgUnitHeadAppointment {
    pub id: Uuid,
    pub target_kind: HeadTargetKind,
    pub target_id: Uuid,
    pub employee_id: Uuid,
    pub employee_name: Option<String>,
    pub head_role: HeadRole,
    #[serde(with = "crate::iso_date")]
    pub valid_from: time::Date,
    #[serde(with = "crate::iso_date::option")]
    pub valid_to: Option<time::Date>,
    pub acting_for_appointment_id: Option<Uuid>,
    pub superseded_by: Option<Uuid>,
    pub note: Option<String>,
    pub created_by: Option<Uuid>,
    pub active: bool,
}

/// List of active and historical appointments for one org unit or workplace as of a calendar date.
#[derive(Debug, Clone, Serialize)]
pub struct OrgUnitHeadAppointmentList {
    #[serde(with = "crate::iso_date")]
    pub as_of: time::Date,
    pub items: Vec<OrgUnitHeadAppointment>,
}

/// Request payload for `POST /api/v1/org-units/{id}/heads` and `POST /api/v1/workplaces/{workplaceId}/heads`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppointHeadRequest {
    pub employee_id: Uuid,
    pub head_role: HeadRole,
    #[serde(default)]
    pub valid_from: Option<String>,
    #[serde(default)]
    pub valid_to: Option<String>,
    #[serde(default)]
    pub acting_for_appointment_id: Option<Uuid>,
    #[serde(default)]
    pub note: Option<String>,
}

/// Request payload for `POST /api/v1/org-heads/{appointmentId}/end`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndHeadRequest {
    #[serde(default)]
    pub valid_to: Option<String>,
}
