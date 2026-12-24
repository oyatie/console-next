// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the ledger row keeps of an act's before and after.

use serde::Serialize;
use time::Date;
use uuid::Uuid;

use super::classification_after;
use crate::lifecycle::event::{EmployeeForLifecycle, NormalizedEmployeeLifecycleTransition};

/// The before/after columns the ledger row keeps for a PROMOTE (grade), an
/// APPOINT, an employment type change or a TRANSFER that names the recorded
/// place of work, so a rescission restores the head.
/// Empty otherwise. Serialized flat into the lifecycle event read (absent
/// fields omitted).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ClassificationColumns {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_grade_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_grade_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_position_kind_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_position_kind_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_job_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_job_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_job_family_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_job_family_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_job: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_job: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_employment_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_employment_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_worksite_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_worksite_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_worksite_address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_worksite_address: Option<String>,
    /// Restore-only (the read shows the event's own contract dates).
    #[serde(skip)]
    pub from_contract_start_date: Option<Date>,
}

pub fn classification_columns(
    head: &EmployeeForLifecycle,
    transition: &NormalizedEmployeeLifecycleTransition,
) -> ClassificationColumns {
    let before = &head.classification;
    let after = classification_after(head, transition);
    match transition.event_type.as_str() {
        "PROMOTE" if transition.classify.to_grade_id.is_some() => ClassificationColumns {
            from_grade_id: before.grade_id,
            to_grade_id: after.grade_id,
            ..ClassificationColumns::default()
        },
        "APPOINT" => ClassificationColumns {
            from_position_kind_id: before.position_kind_id,
            to_position_kind_id: after.position_kind_id,
            from_job_id: before.job_id,
            to_job_id: after.job_id,
            from_job_family_id: before.job_family_id,
            to_job_family_id: after.job_family_id,
            from_job: before.job.clone(),
            to_job: after.job,
            ..ClassificationColumns::default()
        },
        "EMPLOYMENT_TYPE_CHANGE" => ClassificationColumns {
            from_employment_type: head.employment_type.clone(),
            to_employment_type: transition.classify.to_employment_type.clone(),
            from_contract_start_date: head.contract_start_date,
            ..ClassificationColumns::default()
        },
        "TRANSFER" if transition.classify.to_worksite_name.is_some() => ClassificationColumns {
            from_worksite_name: before.worksite_name.clone(),
            to_worksite_name: after.worksite_name,
            from_worksite_address: before.worksite_address.clone(),
            to_worksite_address: after.worksite_address,
            ..ClassificationColumns::default()
        },
        _ => ClassificationColumns::default(),
    }
}
