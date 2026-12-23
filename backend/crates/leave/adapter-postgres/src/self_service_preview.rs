// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::{KernelError, UserId};
use console_leave_application::{
    LeaveApprovalPreviewStepView, SelfLeaveApprovalPreviewView, SelfLeaveFilingState,
};
use console_platform_db::with_org_conn;
use console_platform_request_context::current_org;
use sqlx::Row;
use uuid::Uuid;

use super::{require_self_employee, resolve_employee_unit};
use crate::{PgLeaveError, PgLeaveStore, decisions::scope::deciders};

impl PgLeaveStore {
    pub async fn get_self_approval_preview(
        &self,
        requester: UserId,
    ) -> Result<SelfLeaveApprovalPreviewView, PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        with_org_conn::<_, _, PgLeaveError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let employee_id = require_self_employee(tx, org, requester).await?;
                let (_, _, org_unit) = resolve_employee_unit(tx, org, employee_id).await?;
                let branch_row = sqlx::query(
                    r#"
                    SELECT b.id AS branch_id, b.name AS branch_name
                    FROM person_employees_current e
                    JOIN branches b
                      ON b.org_id = e.org_id AND b.id = e.home_branch_id AND b.deactivated_at IS NULL
                    WHERE e.org_id = $1 AND e.id = $2
                    "#,
                )
                .bind(org.as_uuid())
                .bind(employee_id)
                .fetch_optional(tx.as_mut())
                .await?;

                let Some(branch_row) = branch_row else {
                    return Ok(SelfLeaveApprovalPreviewView {
                        filing_state: SelfLeaveFilingState::HomeBranchRequired,
                        home_branch_id: None,
                        branch_name: None,
                        org_unit,
                        steps: Vec::new(),
                    });
                };

                let home_branch_id: Uuid = branch_row.try_get("branch_id")?;
                let branch_name: String = branch_row.try_get("branch_name")?;

                // Any one of them decides, so they share one step; nobody is named rather than
                // naming someone the decision would refuse.
                let found = deciders(tx, org, requester, (employee_id, home_branch_id)).await?;
                let too_many = found.is_none();
                let mut steps: Vec<_> = found
                    .into_iter()
                    .flatten()
                    .filter(|decider| decider.linked)
                    .map(|decider| LeaveApprovalPreviewStepView {
                        order: 1,
                        step_kind: "approver".to_owned(),
                        role_label: "Leave approver".to_owned(),
                        approver_name: Some(decider.name),
                        approver_position: decider.position,
                    })
                    .collect();
                if steps.is_empty() {
                    steps.push(LeaveApprovalPreviewStepView {
                        order: 1,
                        step_kind: if too_many { "branch_hr" } else { "nobody" }.to_owned(),
                        role_label: "Leave approver".to_owned(),
                        approver_name: None,
                        approver_position: None,
                    });
                }

                Ok(SelfLeaveApprovalPreviewView {
                    filing_state: SelfLeaveFilingState::Ready,
                    home_branch_id: Some(home_branch_id),
                    branch_name: Some(branch_name),
                    org_unit,
                    steps,
                })
            })
        })
        .await
    }
}
