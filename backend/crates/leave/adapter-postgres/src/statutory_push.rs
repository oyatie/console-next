// SPDX-License-Identifier: LicenseRef-Proprietary
use console_inbox_application::EmitInboxDocCommand;
use console_inbox_domain::{InboxDocKind, NewInboxDoc};
use console_kernel_core::{KernelError, LeavePromotionId};
use console_leave_application::{
    ApSubmission, StatutoryPushCommand, StatutoryPushView, leave_promotion_audit_event,
};
use console_leave_domain::{
    PromotionContext, PromotionKind, validate_designated_dates, validate_push,
};
use console_platform_request_context::current_org;
use time::macros::offset;

#[path = "statutory_push_store.rs"]
mod store;
pub(crate) use store::PromotionRecord;
use store::{InsertPromotionRow, PromotionInsert};

use crate::statutory_push_notice::{
    ensure_same_period, notice_body, period_tag, promotion_dedup_key, recorded_designated_dates,
    statutory_basis_snapshot,
};
use crate::{PgLeaveError, PgLeaveStore};

impl PgLeaveStore {
    /// Serve a §61 promotion (round 1/round 2) or a refusal-to-accept-labor
    /// notice: deliver the receipt-gated document into the target's personal
    /// inbox and record the push.
    ///
    /// Idempotent per `(org, target, kind, round, track, leave_period_end)`.
    /// While `leave_promotions_org_id_target_employee_id_kind_round_key` is
    /// retained through the rolling rollout and rollback window, a push for a
    /// different leave period fails closed with a conflict until a follow-up
    /// contract migration retires that legacy constraint.
    pub async fn statutory_push(
        &self,
        command: StatutoryPushCommand,
    ) -> Result<StatutoryPushView, PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let notice_type = command.kind.notice_type();
        let legal_basis = command.kind.legal_basis();
        let kind = command.kind.as_str();
        let served_on = command.occurred_at.to_offset(offset!(+9)).date();
        let tag = period_tag(command.track, command.leave_period_end);

        let unused_days = self
            .unused_leave_days(org, command.target_employee_id)
            .await?;

        let slot_round = if command.kind == PromotionKind::Refusal {
            2
        } else {
            command.round
        };
        let dedup_key = promotion_dedup_key(kind, command.target_employee_id, slot_round, &tag);

        if let Some(existing) = self
            .find_promotion(
                org,
                command.target_employee_id,
                kind,
                slot_round,
                command.track,
                command.leave_period_end,
            )
            .await?
        {
            ensure_same_period(&existing, &dedup_key, "이 단계의 §61 통지가")?;
            return Ok(StatutoryPushView {
                id: existing.id,
                kind: command.kind,
                round: slot_round,
                target_user_id: command.target_user_id,
                inbox_doc_id: existing.inbox_doc_id,
                ap_run_id: None,
                ap_submission: ApSubmission::PendingEngineDefinition,
            });
        }

        if self
            .legacy_promotion_slot_occupied(org, command.target_employee_id, kind, slot_round)
            .await?
        {
            return Err(legacy_slot_conflict());
        }

        let predecessor = match (command.kind, command.round) {
            (PromotionKind::Promotion, 2) => {
                let record = self
                    .find_promotion(
                        org,
                        command.target_employee_id,
                        "promotion",
                        1,
                        command.track,
                        command.leave_period_end,
                    )
                    .await?;
                if let Some(record) = record.as_ref() {
                    let expected =
                        promotion_dedup_key("promotion", command.target_employee_id, 1, &tag);
                    ensure_same_period(record, &expected, "1차 촉구가")?;
                }
                record
            }
            (PromotionKind::Refusal, _) => {
                let record = self
                    .find_promotion(
                        org,
                        command.target_employee_id,
                        "promotion",
                        2,
                        command.track,
                        command.leave_period_end,
                    )
                    .await?;
                if let Some(record) = record.as_ref() {
                    let expected =
                        promotion_dedup_key("promotion", command.target_employee_id, 2, &tag);
                    ensure_same_period(record, &expected, "2차 통보가")?;
                }
                record
            }
            _ => None,
        };

        let context = PromotionContext {
            track: command.track,
            period_end: command.leave_period_end,
            served_on,
            first_round_served_on: match (command.kind, command.round) {
                (PromotionKind::Promotion, 2) => predecessor.as_ref().map(|r| r.served_on),
                _ => None,
            },
            second_round_served_on: match command.kind {
                PromotionKind::Refusal => predecessor.as_ref().map(|r| r.served_on),
                PromotionKind::Promotion => None,
            },
        };
        let round =
            validate_push(command.kind, command.round, &context).map_err(PgLeaveError::Domain)?;

        let designated_dates = match (command.kind, round) {
            (PromotionKind::Promotion, 2) => {
                validate_designated_dates(
                    &command.designated_dates,
                    served_on,
                    command.leave_period_end,
                )
                .map_err(PgLeaveError::Domain)?;
                command.designated_dates.clone()
            }
            (PromotionKind::Refusal, _) => {
                if !command.designated_dates.is_empty() {
                    return Err(KernelError::validation(
                        "노무수령거부 통지는 2차 통보에 기록된 지정 사용 시기를 그대로 \
                         인용합니다 — 별도의 지정 날짜를 받지 않습니다",
                    )
                    .into());
                }
                let recorded = predecessor
                    .as_ref()
                    .map(|record| recorded_designated_dates(&record.payload))
                    .transpose()?
                    .unwrap_or_default();
                if recorded.is_empty() {
                    return Err(KernelError::conflict(
                        "기록된 2차 통보에 지정된 사용 시기가 없어 노무수령거부를 \
                         특정할 수 없습니다 (근로기준법 제61조제1항제2호)",
                    )
                    .into());
                }
                recorded
            }
            _ => {
                if !command.designated_dates.is_empty() {
                    return Err(KernelError::validation(
                        "1차 촉구는 사용 시기를 지정하지 않습니다 — 근로자가 정하여 \
                         회신합니다 (근로기준법 제61조제1항제1호)",
                    )
                    .into());
                }
                Vec::new()
            }
        };

        let statutory_basis =
            statutory_basis_snapshot(&command, round, served_on, &designated_dates)?;
        let (title, body) = notice_body(&command, round, &unused_days, &designated_dates);
        let doc = NewInboxDoc::new(
            InboxDocKind::LegalNotice,
            &title,
            Some(notice_type),
            Some(legal_basis),
            Some("leave_promotion"),
            Some(&dedup_key),
            body,
        )
        .map_err(PgLeaveError::Domain)?;

        let emitted = self
            .inbox
            .emit(EmitInboxDocCommand {
                actor: Some(command.actor),
                recipient: command.target_user_id,
                doc,
                dedup_key: Some(dedup_key.clone()),
                trace: command.trace.clone(),
                occurred_at: command.occurred_at,
            })
            .await
            .map_err(PgLeaveError::Domain)?;

        let id = LeavePromotionId::new();
        let inbox_doc_id = *emitted.id.as_uuid();
        let target_user = *command.target_user_id.as_uuid();
        let actor = *command.actor.as_uuid();
        let event = leave_promotion_audit_event(
            "leave_promotion.push",
            Some(command.actor),
            id,
            command.trace,
            command.occurred_at,
        )?
        .with_branch(console_kernel_core::BranchId::from_uuid(command.branch_id))
        .with_org(org)
        .with_snapshots(
            None,
            Some(serde_json::json!({
                "kind": command.kind.as_str(),
                "round": round,
                "target_user_id": target_user,
                "inbox_doc_id": inbox_doc_id,
                "legal_basis": legal_basis,
                "unused_days": unused_days,
                "statutory_basis": statutory_basis,
                "ap_submission": "pending_engine_definition",
            })),
        );

        let existing_id = self
            .insert_promotion_row(
                event,
                InsertPromotionRow {
                    id,
                    branch_id: command.branch_id,
                    target_user_id: target_user,
                    target_employee_id: command.target_employee_id,
                    kind,
                    round,
                    track: command.track.as_str(),
                    leave_period_end: command.leave_period_end,
                    inbox_doc_id,
                    legal_basis,
                    actor,
                },
            )
            .await;

        let push = match existing_id {
            Ok(PromotionInsert::Inserted) => (id, inbox_doc_id),
            Ok(PromotionInsert::Duplicate) => match self
                .find_promotion(
                    org,
                    command.target_employee_id,
                    kind,
                    round,
                    command.track,
                    command.leave_period_end,
                )
                .await?
            {
                Some(record) => {
                    ensure_same_period(&record, &dedup_key, "이 단계의 §61 통지가")?;
                    (record.id, record.inbox_doc_id)
                }
                None => return Err(legacy_slot_conflict()),
            },
            Err(other) => return Err(other),
        };

        Ok(StatutoryPushView {
            id: push.0,
            kind: command.kind,
            round,
            target_user_id: command.target_user_id,
            inbox_doc_id: push.1,
            ap_run_id: None,
            ap_submission: ApSubmission::PendingEngineDefinition,
        })
    }
}

const PROMOTION_PERIOD_SLOT_OCCUPIED: &str = "leave.promotion.period_slot_occupied";

fn legacy_slot_conflict() -> PgLeaveError {
    KernelError::conflict(
        "an existing statutory leave promotion for another leave period occupies this round slot",
    )
    .with_code(PROMOTION_PERIOD_SLOT_OCCUPIED)
    .into()
}

#[cfg(test)]
mod tests {
    use super::{PROMOTION_PERIOD_SLOT_OCCUPIED, legacy_slot_conflict};
    use crate::PgLeaveError;
    use console_kernel_core::ErrorKind;

    #[test]
    fn legacy_slot_conflict_uses_stable_code_without_db_constraint_name() {
        let err = legacy_slot_conflict();
        assert_eq!(err.kind(), ErrorKind::Conflict);
        match err {
            PgLeaveError::Domain(kernel) => {
                assert_eq!(kernel.code, Some(PROMOTION_PERIOD_SLOT_OCCUPIED));
                assert!(!kernel.message.contains("leave_promotions_org_id"));
                assert!(!kernel.message.contains("_key"));
            }
            other => panic!("expected domain conflict, got {other:?}"),
        }
    }
}
