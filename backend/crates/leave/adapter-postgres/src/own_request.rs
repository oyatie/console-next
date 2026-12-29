// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a person does with their own leave request: take it back while nobody has decided it, or,
//! as the only one who can decide leave, approve it on the governed exception they recorded for it.
use super::scope::{accounts, decides};
use super::*;
use sqlx::Transaction;

/// Who else could decide a request, for a viewer who may not because it is their own.
pub enum OthersWhoDecide {
    Nobody,
    /// Only accounts that could once they are linked to their person records.
    OnlyUnlinked(Vec<uuid::Uuid>),
    Somebody,
}

/// Whoever else could decide the leave of `employee` routed to `branch`.
pub async fn others_who_decide_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    requester: UserId,
    (employee, branch): (uuid::Uuid, uuid::Uuid),
) -> Result<OthersWhoDecide, PgLeaveError> {
    let routed = (employee, branch);
    let mut unlinked = Vec::new();
    for account in accounts(tx, org, requester, employee, None).await? {
        if decides(tx, org, account.id, routed).await? {
            if account.linked {
                return Ok(OthersWhoDecide::Somebody);
            }
            unlinked.push(account.id);
        }
    }
    Ok(if unlinked.is_empty() {
        OthersWhoDecide::Nobody
    } else {
        OthersWhoDecide::OnlyUnlinked(unlinked)
    })
}

/// The locks an approval takes, in its order, for a caller whose own transaction approves.
pub async fn lock_approval_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    request: &ResolveLeaveChargeQuery,
) -> Result<(), PgLeaveError> {
    sqlx::query("SELECT 1 FROM employees WHERE org_id = $1 AND id = $2 FOR NO KEY UPDATE")
        .bind(request.org_id.as_uuid())
        .bind(request.subject_employee_id)
        .execute(tx.as_mut())
        .await
        .inspect_err(console_platform_db::mark_person_busy)?;
    lock_periods(tx, request.org_id, request.start_date, request.end_date).await
}

/// Approves on `exception`, which this transaction recorded and spent for this request, with the
/// charge the decider was shown where the request carries another or none.
pub async fn approve_as_sole_holder_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    command: &DecideLeaveRequestCommand,
    request: &ResolveLeaveChargeQuery,
    shown: Option<CurrentCharge>,
    exception: uuid::Uuid,
) -> Result<(), PgLeaveError> {
    let charge = shown_charge(request, shown)?.map(|c| serde_json::Value::Array(c.into()));
    let outcome: String =
        sqlx::query_scalar("SELECT hr_api.approve_leave_as_sole_holder($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(request.org_id.as_uuid())
            .bind(command.request_id.as_uuid())
            .bind(command.decider.as_uuid())
            .bind(command.expected_version)
            .bind(exception)
            .bind(charge)
            .bind(command.trace.trace_id())
            .bind(command.trace.span_id())
            .fetch_one(tx.as_mut())
            .await
            .map_err(map_leave_command_sqlx)?;
    if outcome != "decided" {
        return Err(PgLeaveError::ChargeReviewRequired(Vec::new()));
    }
    Ok(())
}

impl PgLeaveStore {
    /// Takes back `requester`'s own request; refused once it is decided.
    pub async fn withdraw_request(
        &self,
        request: LeaveRequestId,
        requester: UserId,
        trace: console_kernel_core::TraceContext,
    ) -> Result<(), PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        self.command_row(
            sqlx::query("SELECT leave_api.withdraw_request($1,$2,$3,$4,$5)")
                .bind(org.as_uuid())
                .bind(request.as_uuid())
                .bind(requester.as_uuid())
                .bind(trace.trace_id())
                .bind(trace.span_id()),
        )
        .await?;
        Ok(())
    }
}
