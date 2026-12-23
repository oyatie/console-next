// SPDX-License-Identifier: LicenseRef-Proprietary
//! Request and response contracts for `GET /api/v1/hr/people/data-health`.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

pub use super::data_health_work::{Step, Window};

#[derive(Debug, Default, Deserialize)]
pub struct DataHealthQuery {
    pub category: Option<String>,
    pub limit: Option<i64>,
    /// One status or a comma-separated list, as the directory list takes it.
    pub status: Option<String>,
    pub legal_entity_id: Option<Uuid>,
    pub workplace_id: Option<Uuid>,
    /// The steps whose work is wanted, comma-separated; every step without it.
    pub steps: Option<String>,
    /// One person of the cohort alone.
    pub employee_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DataHealthCohort {
    pub total: i64,
    pub active: i64,
    pub on_leave: i64,
    pub pre_hire: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RegisterCategoryMissing {
    pub birth: i64,
    pub job: i64,
    pub hire: i64,
    pub contract_end: i64,
    pub sex: i64,
    pub address: i64,
    pub career: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatutoryRegisterHealth {
    pub complete_count: i64,
    pub incomplete_count: i64,
    pub missing_by_category: RegisterCategoryMissing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IdTypeBreakdown {
    pub rrn: i64,
    pub arc: i64,
    pub domestic_residence: i64,
    pub not_issued: i64,
    pub unset: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IdHealthSummary {
    pub rrn_recorded: i64,
    pub not_issued: i64,
    pub missing: i64,
    pub by_type: IdTypeBreakdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlacementHealthSummary {
    pub placed: i64,
    pub unplaced: i64,
    pub department_missing: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BankAccountHealth {
    pub registered: i64,
    pub missing: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IdentityReviewHealth {
    pub needs_review: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FailedActionsHealth {
    pub count: i64,
}

/// Foreign workers' nationality and residence status, counted where they apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ForeignWorkerHealth {
    pub nationality_missing: i64,
    pub residence_missing: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DataHealthDrilldownItem {
    pub employee_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_number: Option<String>,
    pub employment_status: String,
    pub missing_categories: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LatestImportRunHealth {
    pub run_id: Uuid,
    pub status: String,
    pub candidate_rows: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub applied_at: Option<OffsetDateTime>,
}

/// A person as the directory list names them to the same reader.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DataHealthPerson {
    pub employee_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_number: Option<String>,
    pub name: String,
}

/// One detail missing for one step on one day, and the people missing it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DataHealthWorkRow {
    pub step: Step,
    pub field: String,
    /// Absent when no step with a day of its own waits for the detail.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_on: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_in_days: Option<i64>,
    pub window: Window,
    pub statutory: bool,
    /// The insurer whose report is due first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub insurer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pay_group: Option<String>,
    /// `YYYY-MM`: the month the payroll is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pay_month: Option<String>,
    pub people_count: i64,
    pub first: DataHealthPerson,
    pub employee_ids: Vec<Uuid>,
    /// Those of `employee_ids` whose detail this reader may record.
    pub recordable_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DataHealthStepCount {
    pub step: Step,
    pub people: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DataHealthPlaceCount {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legal_entity_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workplace_id: Option<Uuid>,
    pub people: i64,
}

/// The rows of a group, and the people in them, each once.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct DataHealthTally {
    pub people: i64,
    pub rows: i64,
}

/// Missing details by the step they block, for the steps asked for. The tallies are of every row,
/// of which `rows` holds the soonest of each window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DataHealthWork {
    pub overdue: DataHealthTally,
    pub week: DataHealthTally,
    /// Overdue, this week and later.
    pub dated: DataHealthTally,
    pub undated: DataHealthTally,
    pub rows: Vec<DataHealthWorkRow>,
    /// People by step, whichever steps are asked for.
    pub steps: Vec<DataHealthStepCount>,
    /// People with work by place, whichever place is chosen.
    pub places: Vec<DataHealthPlaceCount>,
    /// Details nobody is missing.
    pub complete: Vec<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PeopleDataHealthResponse {
    pub cohort: DataHealthCohort,
    pub statutory_register: StatutoryRegisterHealth,
    /// Only for a manager of every record: over one named person the kinds tell who is a foreigner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id_summary: Option<IdHealthSummary>,
    pub placement_summary: PlacementHealthSummary,
    pub bank_account: BankAccountHealth,
    pub identity_review: IdentityReviewHealth,
    pub failed_actions: FailedActionsHealth,
    /// Only for a manager of the records (personal facts).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreign_worker: Option<ForeignWorkerHealth>,
    /// Emergency contacts a roster import recorded and the employee has not confirmed; only
    /// for a manager of the records.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emergency_contacts_pending: Option<i64>,
    pub drilldown_items: Vec<DataHealthDrilldownItem>,
    pub work: DataHealthWork,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_import: Option<LatestImportRunHealth>,
}
