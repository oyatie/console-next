// SPDX-License-Identifier: LicenseRef-Proprietary
//! The decisions on one leave request: approve, or ask for another time. The law gives the employer
//! no refusal of leave a person has; only a request for more days than are left may be rejected or
//! returned.
use super::decision::changed;
use super::decision::step_up::{DecisionErr, admit_sole_holder, sole_holder_step_up};
use super::decision_request::{Decision, DecisionRequest};
use super::leave_document::{Opened, charge_query, open};
use super::leave_sole_holder;
use super::*;
use console_kernel_core::{BranchScope, ErrorKind, LeaveRequestId, TraceContext};
use console_leave_adapter_postgres::PgLeaveStore;
use console_leave_adapter_postgres::decisions::DecideLeaveRequestCommand;
use console_leave_domain::{LeaveDecision, validate_decision_comment};
use serde_json::json;

fn unavailable() -> KernelError {
    KernelError::conflict("this document is not awaiting your decision")
        .with_code("approval_decision_unavailable")
}

pub(super) async fn decide(
    state: &Approvals,
    store: &PgLeaveStore,
    p: &Principal,
    id: Uuid,
    mut body: DecisionRequest,
) -> Result<Value, DecisionErr> {
    let step_up = body.sole_holder_step_up.take();
    let opened = open(store, p, id)
        .await
        .and_then(|found| found.ok_or_else(document::missing))
        .map_err(DecisionErr::Kernel)?;
    let (decision, comment) = admit(&opened, &body).map_err(DecisionErr::Kernel)?;
    let outcome = match decision {
        LeaveDecision::Approve => "APPROVED",
        LeaveDecision::TimeChange => "TIME_CHANGE",
        LeaveDecision::Reject => "REJECTED",
        LeaveDecision::Return => "RETURNED",
    };
    let command = DecideLeaveRequestCommand {
        request_id: LeaveRequestId::from_uuid(id),
        decider: p.user_id,
        branch_scope: BranchScope::All,
        expected_version: Some(opened.row.request_version),
        decision,
        comment,
        trace: TraceContext::generate(),
        occurred_at: OffsetDateTime::now_utc(),
    };
    let decided = if opened.document["my_actions"]["sole_holder"].is_null() {
        store
            .decide_as_shown(
                command,
                opened
                    .recharge
                    .filter(|_| decision != LeaveDecision::TimeChange),
            )
            .await
            .map(drop)
            .map_err(KernelError::from)
    } else {
        admit_sole_holder(
            decision == LeaveDecision::Approve,
            body.sole_holder_acknowledged,
        )
        .map_err(DecisionErr::Kernel)?;
        let query = charge_query(p, &opened.row).map_err(DecisionErr::Kernel)?;
        let step_up = sole_holder_step_up(state, step_up)?;
        let seen = body.seen_fingerprint;
        leave_sole_holder::approve(
            store.pool(),
            p,
            (opened.row, seen),
            (command, query, opened.recharge),
            step_up,
        )
        .await
    };
    decided
        .map_err(|error| match error.code {
            // Somebody else decided it between the read above and the write.
            Some("leave_concurrent_modification" | "lifecycle.refuse.stale_version") => changed(),
            None if error.kind == ErrorKind::Conflict => changed(),
            _ => error,
        })
        .map_err(DecisionErr::Kernel)?;
    Ok(json!({ "decision": outcome, "status": outcome }))
}

/// The decision and its comment, where the document as it stands now offers it.
fn admit(
    opened: &Opened,
    body: &DecisionRequest,
) -> Result<(LeaveDecision, Option<String>), KernelError> {
    if opened.document["fingerprint"] != json!(body.seen_fingerprint) {
        return Err(changed());
    }
    let actions = &opened.document["my_actions"];
    let (decision, offered) = match body.decision {
        Decision::Approve => (LeaveDecision::Approve, opened.refusal.is_none()),
        Decision::TimeChange => (LeaveDecision::TimeChange, true),
        Decision::Reject => (LeaveDecision::Reject, !actions["over_balance"].is_null()),
        Decision::Return => (LeaveDecision::Return, !actions["over_balance"].is_null()),
    };
    if actions["kind"] != "approve" || !offered {
        return Err(opened.refusal.map_or_else(unavailable, |code| {
            KernelError::conflict("this leave request cannot be decided that way now")
                .with_code(code)
        }));
    }
    if decision == LeaveDecision::TimeChange && body.opinion.trim().is_empty() {
        return Err(
            KernelError::validation("opinion: the applicant is told why")
                .with_code("leave_time_change_message_required")
                .with_field("opinion"),
        );
    }
    let comment = validate_decision_comment(decision, Some(&body.opinion))
        .map_err(|error| error.with_field("opinion"))?;
    Ok((decision, comment))
}

/// One request of a bulk approval: only as the list showed it, charge included.
pub(super) async fn approve_listed(
    state: &Approvals,
    store: &PgLeaveStore,
    p: &Principal,
    id: Uuid,
    (revision, comment): (i64, Option<String>),
) -> Result<Value, KernelError> {
    let opened = open(store, p, id).await?.ok_or_else(document::missing)?;
    if opened.row.request_version != revision {
        return Err(changed());
    }
    if opened.row.status == "pending" && opened.row.charge_micros.is_none() {
        return Err(
            KernelError::conflict("the charge is confirmed on the document itself")
                .with_code("leave_calendar_review_required"),
        );
    }
    if opened.recharge.is_some() {
        return Err(changed());
    }
    let body = DecisionRequest {
        decision: Decision::Approve,
        seen_fingerprint: opened.document["fingerprint"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        opinion: comment.unwrap_or_default(),
        reason_code: None,
        note: None,
        step_up: None,
        sole_holder_acknowledged: false,
        sole_holder_step_up: None,
    };
    decide(state, store, p, id, body)
        .await
        .map_err(DecisionErr::into_kernel)
}

#[cfg(test)]
mod tests {
    use super::super::leave::PREFIX;
    use super::*;

    #[test]
    fn a_document_id_names_a_leave_request_only_with_its_prefix() {
        let id = Uuid::from_u128(7);
        assert_eq!(super::super::leave::key(&format!("{PREFIX}{id}")), Some(id));
        assert_eq!(super::super::leave::key(&id.to_string()), None);
        assert_eq!(super::super::leave::key("payroll_run:x"), None);
    }
}
