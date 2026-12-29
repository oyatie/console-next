//! `POST /change-requests/{id}/decide`: a second HR person applies or declines
//! (the named assignee answers an answer kind); the requester withdraws. The
//! requester never decides (domain rule, DB CHECK).

use console_hr_domain::requests::{
    ChangeRequestDecision, ChangeRequestKind, CloseRefusal, check_close, validate_answer,
};
use console_kernel_core::{AuditAction, AuditEvent, KernelError, TraceContext};
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use http::StatusCode;
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use super::cedar::{DecideFacts, enforce_change_request_decide};
use super::read::{change_request_from_row, hydrate_subject_meta};
use super::values::readable_to_approve;
use super::{
    ChangeRequestResponse, DecideChangeRequest, approval_class, note, reason_code, refusal,
};
use crate::authz::{HrReach, hr_reach, person_in_reach};
use crate::corrections::{SecondPersonContext, apply_requested_correction_in_tx};
use crate::pay_right::{asks_for_pay, pay_changeable, pay_right_required};
use crate::{HrError, HrService, change_request_columns};

fn close_refusal(refused: CloseRefusal) -> HrError {
    match refused {
        CloseRefusal::AlreadyClosed => refusal(
            StatusCode::CONFLICT,
            "change_request_closed",
            "the change request is already closed",
        ),
        CloseRefusal::SelfDecision => refusal(
            StatusCode::UNPROCESSABLE_ENTITY,
            "change_request_self_decision",
            "the requester cannot decide their own change request",
        ),
        CloseRefusal::NotRequester => refusal(
            StatusCode::FORBIDDEN,
            "change_request_not_requester",
            "only the requester can withdraw a change request",
        ),
        CloseRefusal::NotAssignee => refusal(
            StatusCode::FORBIDDEN,
            "change_request_not_assignee",
            "the change request is assigned to another person",
        ),
    }
}

impl HrService {
    pub async fn decide_change_request(
        &self,
        principal: Principal,
        request_id: Uuid,
        body: DecideChangeRequest,
        holders: SecondPersonContext,
    ) -> Result<ChangeRequestResponse, HrError> {
        let decision = ChangeRequestDecision::parse(body.decision.trim())?;
        // Apply and decline are the HR tier's, except that the named assignee
        // answers an answer kind; withdrawing is the requester's. Outside HR
        // the row decides (below), so a named handler is never a dead end.
        let reach = hr_reach(&principal, Feature::EmployeeDirectoryManage).ok();
        let reason = reason_code(&body.reason_code, "reason_code")?;
        let note = note(body.note.as_deref())?;
        let me = *principal.user_id.as_uuid();
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        let org_units = self.org_units.clone();
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let row = sqlx::query(concat!(
                    "SELECT ",
                    change_request_columns!(),
                    " FROM change_requests WHERE org_id = $1 AND id = $2 FOR UPDATE"
                ))
                .bind(org_uuid)
                .bind(request_id)
                .fetch_optional(tx.as_mut())
                .await?
                .ok_or_else(not_found)?;
                let current = change_request_from_row(&row)?;
                let kind = ChangeRequestKind::parse(&current.kind)?;
                let mut holders = holders;
                if let Some(key) = approval_class(kind)? {
                    holders.routed = console_settings_adapter_postgres::approval_routes_in_tx(
                        tx.as_mut(), org, key,
                    )
                    .await?;
                }
                // AX-5: HR decides a request about a person inside its grant
                // set (the whole tenant for any other subject).
                let hr = match &reach {
                    Some(HrReach::All) => true,
                    Some(reach) if current.subject_type == "EMPLOYEE" => {
                        person_in_reach(tx, reach, current.subject_id).await?
                    }
                    _ => false,
                };
                // Outside HR a caller sees only requests it filed or is named on.
                let named = current.assignee_user_id == Some(me);
                if !hr && current.requested_by != me && !named {
                    return Err(not_found());
                }
                // Who may apply or decline is Cedar's; withdrawal is the
                // requester's own act (check_close). A caller without the
                // permission is refused before the close rules, a holder after
                // them, so self-decision keeps its own 422 code.
                let decides = decision != ChangeRequestDecision::Withdraw;
                let holds = kind.reviewer(hr, named);
                let cedar = || {
                    let facts = DecideFacts {
                        actor_is_requester: current.requested_by == me,
                        actor_holds_permission: holds,
                        holders,
                        step_up: false,
                        is_apply: decision == ChangeRequestDecision::Apply,
                    };
                    enforce_change_request_decide(
                        &principal,
                        "change_request",
                        request_id.to_string(),
                        facts,
                    )
                };
                if decides && !holds {
                    cedar()?;
                }
                if decides && kind == ChangeRequestKind::ImportRollback {
                    crate::import::rollback::enforce(&principal,
                        console_platform_authz::cedar_pbac::actions::import_rollback::RollbackFacts {
                            actor_holds_permission: holds, setup: false, routed: true,
                            other_eligible_holders: i64::try_from(holders.other_eligible_holders).unwrap_or(i64::MAX),
                            sole_holder_refuse: holders.sole_holder_refuse, step_up: false,
                            filing: false, actor_is_requester: current.requested_by == me,
                        })?;
                }
                check_close(
                    &current.status,
                    current.requested_by,
                    current.assignee_user_id,
                    me,
                    decision,
                )
                .map_err(close_refusal)?;
                validate_answer(kind, decision, note.as_deref())?;
                if decides && holds {
                    cedar()?;
                }
                // Nobody decides on a pay they may not change, nor on one they were not shown.
                if decides
                    && asks_for_pay(&current.payload)
                    && pay_changeable(tx, &principal, &[current.subject_id]).await?.is_empty()
                {
                    return Err(pay_right_required());
                }
                // Kinds with something to carry out apply it in this transaction.
                let mut events = if decision == ChangeRequestDecision::Apply {
                    readable_to_approve(tx, &principal, &current).await?;
                    apply_requested_correction_in_tx(
                        tx,
                        &principal,
                        &current,
                        (holders, org_units.as_deref()),
                    )
                    .await?
                } else {
                    Vec::new()
                };
                let decided = decision != ChangeRequestDecision::Withdraw;
                let row = sqlx::query(concat!(
                    "UPDATE change_requests SET status = $3, decided_by = $4, \
                     decision_reason_code = $5, decision_note = $6, decided_at = now() \
                     WHERE org_id = $1 AND id = $2 RETURNING ",
                    change_request_columns!()
                ))
                .bind(org_uuid)
                .bind(request_id)
                .bind(decision.closed_status())
                .bind(decided.then_some(me))
                .bind(decided.then_some(reason.as_str()))
                .bind(note.as_deref())
                .fetch_one(tx.as_mut())
                .await?;
                let mut closed = change_request_from_row(&row)?;
                hydrate_subject_meta(tx, org_uuid, &mut closed).await?;
                let event = AuditEvent::new(
                    Some(principal.user_id),
                    AuditAction::new("change_request.decide").map_err(HrError::from_kernel)?,
                    "change_request",
                    closed.id.to_string(),
                    TraceContext::generate(),
                    OffsetDateTime::now_utc(),
                )
                .with_org(org)
                .with_snapshots(
                    Some(json!({ "status": &current.status })),
                    Some(json!({
                        "status": &closed.status,
                        "kind": &closed.kind,
                        "reason_code": reason,
                        "requested_by": closed.requested_by,
                    })),
                );
                events.push(event);
                if kind == ChangeRequestKind::ImportRollback && decision != ChangeRequestDecision::Apply {
                    events.push(crate::import::rollback::request_closed_event(&principal, &closed)?);
                }
                Ok((closed, events))
            })
        })
        .await
    }
}

pub(super) fn not_found() -> HrError {
    HrError::from_kernel(KernelError::not_found(
        "change request was not found in this organization",
    ))
}
