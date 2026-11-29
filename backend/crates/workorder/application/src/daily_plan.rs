// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyPlanItemSummary {
    pub work_order_id: Option<WorkOrderId>,
    pub request_no: Option<String>,
    pub equipment_no: Option<String>,
    pub management_no: Option<String>,
    pub customer_name: Option<String>,
    pub site_name: Option<String>,
    pub description: String,
    pub sort_order: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyPlanSummary {
    pub id: DailyPlanId,
    #[serde(default)]
    pub mechanic_name: Option<String>,
    pub branch_id: BranchId,
    pub mechanic_id: UserId,
    #[serde(with = "iso_date")]
    pub plan_date: Date,
    pub status: DailyPlanStatus,
    pub items: Vec<DailyPlanItemSummary>,
}

/// Query for the approval-queue list of daily work plans (#19.17). Branch-scoped
/// to the caller; an optional `plan_date` narrows to one day. Intentionally
/// carries NO status filter so DRAFT/REQUESTED plans surface to approvers — the
/// reporting read filters APPROVED/FINAL_CONFIRMED separately and is unchanged.
#[derive(Debug, Clone)]
pub struct DailyPlanListQuery {
    pub audience: console_kernel_core::BranchAudience,
    pub plan_date: Option<Date>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyPlanListPage {
    pub items: Vec<DailyPlanSummary>,
}
