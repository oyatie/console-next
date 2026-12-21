// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::*;
use console_orgchange_domain::StepDecisionCommand;

impl PgOrgChangeStore {
    pub async fn decide_step(
        &self,
        actor: UserId,
        id: Uuid,
        step_id: Uuid,
        approved: bool,
        memo: Option<String>,
    ) -> Result<OrgChangeDetail, PgOrgChangeError> {
        let cmd = StepDecisionCommand {
            approved,
            memo,
            ..Default::default()
        };
        self.decide_step_command(actor, id, step_id, cmd).await
    }

    /// Refuses, exactly as for an unknown id, a request `actor` neither reads nor may decide,
    /// without locking it. A caller confined to its grants calls it before deciding.
    pub async fn reveal_decision(&self, actor: UserId, id: Uuid) -> Result<(), PgOrgChangeError> {
        let org = current_org().map_err(KernelError::from)?;
        with_org_conn(&self.pool, org, |tx| {
            Box::pin(async move {
                let scope = super::StepDecisionScope::Request(id);
                if super::step_decision_facts_in_tx(tx, org, actor, scope)
                    .await?
                    .iter()
                    .any(|f| f.read || f.decision.holds_permission)
                {
                    Ok(())
                } else {
                    Err(KernelError::not_found("org-change request was not found").into())
                }
            })
        })
        .await
    }

    pub async fn decide_step_command(
        &self,
        actor: UserId,
        id: Uuid,
        step_id: Uuid,
        command: StepDecisionCommand,
    ) -> Result<OrgChangeDetail, PgOrgChangeError> {
        let next_decision = command.effective_decision();
        let approved = next_decision == StepDecision::Approved;
        if let Some(memo) = &command.memo {
            bounded_text(memo, "memo", 2000)?;
        }
        if command.returned && !self.releases.returns {
            // A previous release still reading this database cannot parse RETURNED.
            return Err(
                KernelError::forbidden("returning a request is not released yet")
                    .with_code("feature_not_released")
                    .into(),
            );
        }
        let org = current_org().map_err(KernelError::from)?;
        let sole_holder_port = self.sole_holder_decision.clone();
        with_audits(&self.pool, org, move |tx| {
            Box::pin(async move {
                let request = lock_request(tx, id).await?;
                super::decision_admission::admit(tx, org, actor, id, &request, &command).await?;
                if request.status != OrgChangeStatus::InApproval {
                    return Err(KernelError::conflict(
                        "only an IN_APPROVAL request can receive approval decisions",
                    )
                    .into());
                }
                let step = sqlx::query(
                    "SELECT round, step_order, role_key, decision, assigned_user_id, \
                            eligible_user_ids, required_grant \
                     FROM org_change_approval_steps \
                     WHERE id = $1 AND request_id = $2 FOR UPDATE",
                )
                .bind(step_id)
                .bind(id)
                .fetch_optional(tx.as_mut())
                .await?
                .ok_or_else(|| KernelError::not_found("approval step was not found"))?;
                let step_round: i16 = step.try_get("round")?;
                let step_order: i16 = step.try_get("step_order")?;
                let role_key: String = step.try_get("role_key")?;
                let gate = super::step_authority::StepGate::new(
                    step.try_get("assigned_user_id")?,
                    step.try_get("eligible_user_ids")?,
                    step.try_get("required_grant")?,
                );
                let latest_round: i16 = sqlx::query_scalar(
                    "SELECT COALESCE(MAX(round), 1)::smallint FROM org_change_approval_steps \
                     WHERE request_id = $1",
                )
                .bind(id)
                .fetch_one(tx.as_mut())
                .await?;
                if step_round != latest_round {
                    return Err(KernelError::conflict(
                        "approval step belongs to a prior submission round",
                    )
                    .into());
                }
                let decision =
                    StepDecision::from_db(step.try_get::<String, _>("decision")?.as_str())?;
                if decision != StepDecision::Pending {
                    return Err(KernelError::conflict("approval step is already decided").into());
                }
                let lowest_pending: Option<i16> = sqlx::query_scalar(
                    "SELECT min(step_order) FROM org_change_approval_steps \
                     WHERE request_id = $1 AND round = $2 AND decision = 'PENDING'",
                )
                .bind(id)
                .bind(latest_round)
                .fetch_one(tx.as_mut())
                .await?;
                if lowest_pending != Some(step_order) {
                    return Err(
                        KernelError::conflict("approval steps must be decided in order").into(),
                    );
                }

                let (acted_as_delegate_for, tenant_read) = super::step_authority::decision_authority_in_tx(
                    tx,
                    org,
                    actor,
                    (id, latest_round, &request),
                    &gate,
                )
                .await?;
                super::decision_admission::decision_rules(tx, org, &command).await?;

                let now = OffsetDateTime::now_utc();
                let exception = if approved && let Some(assertion) = command.step_up.clone() {
                    Some(
                        super::sole_holder_decision::record(
                            tx,
                            org,
                            actor,
                            id,
                            &command,
                            assertion,
                            sole_holder_port.as_deref(),
                        )
                        .await?,
                    )
                } else {
                    None
                };
                if exception.is_none() && next_decision != StepDecision::Returned {
                    sqlx::query(
                        "INSERT INTO gov_approvals \
                         (org_id, request_ref, kind, requested_by, approver_id, decision, decided_at) \
                         VALUES ($1, $2, 'org_change_step', $3, $4, $5, $6)",
                    )
                    .bind(*org.as_uuid())
                    .bind(step_id)
                    .bind(request.drafted_by)
                    .bind(*actor.as_uuid())
                    .bind(if approved { "approved" } else { "rejected" })
                    .bind(now)
                    .execute(tx.as_mut())
                    .await?;
                }

                sqlx::query(
                    "UPDATE org_change_approval_steps SET decision = $2, decided_by = $3, \
                     decided_at = $4, memo = $5, sole_holder_exception_id = $6, \
                     reason_code = $7, acted_as_delegate_for = $8 WHERE id = $1",
                )
                .bind(step_id)
                .bind(next_decision.as_db())
                .bind(*actor.as_uuid())
                .bind(now)
                .bind(command.memo.as_deref())
                .bind(exception)
                .bind(command.reason_code.as_deref().filter(|_| !approved))
                .bind(acted_as_delegate_for)
                .execute(tx.as_mut())
                .await?;
                if let Some(exception_id) = exception {
                    super::sole_holder_decision::record_finding_in_tx(
                        tx,
                        org,
                        actor,
                        &request,
                        id,
                        step_id,
                        exception_id,
                    )
                    .await;
                }

                let next_status = match next_decision {
                    StepDecision::Approved => {
                        let pending: i64 = sqlx::query_scalar(
                            "SELECT count(*) FROM org_change_approval_steps \
                             WHERE request_id = $1 AND round = $2 AND decision = 'PENDING'",
                        )
                        .bind(id)
                        .bind(latest_round)
                        .fetch_one(tx.as_mut())
                        .await?;
                        (pending == 0).then_some(OrgChangeStatus::Approved)
                    }
                    StepDecision::Rejected => Some(OrgChangeStatus::Rejected),
                    StepDecision::Returned => Some(OrgChangeStatus::Returned),
                    StepDecision::Pending => None,
                };
                if let Some(next) = next_status {
                    request.status.can_transition_to(next)?;
                    sqlx::query(
                        "UPDATE org_change_requests SET status = $2, updated_at = $3 WHERE id = $1",
                    )
                    .bind(id)
                    .bind(next.as_db())
                    .bind(now)
                    .execute(tx.as_mut())
                    .await?;
                }
                // A decision taken on a delegator's authority names them in the trail.
                let event_reason = match acted_as_delegate_for {
                    Some(delegator) => {
                        format!("{role_key}:{}:delegate_for={delegator}", next_decision.as_db())
                    }
                    None => format!("{role_key}:{}", next_decision.as_db()),
                };
                insert_event_with_code(
                    tx,
                    org,
                    id,
                    actor,
                    if next_decision == StepDecision::Returned {
                        "step.return"
                    } else {
                        "step.decide"
                    },
                    Some(request.status),
                    next_status,
                    Some(&event_reason),
                    command.reason_code.as_deref().filter(|_| !approved),
                    now,
                )
                .await?;
                let mut detail = require_detail(tx, id).await?;
                super::sole_holder_decision::attach_offer(
                    tx,
                    org,
                    actor,
                    id,
                    sole_holder_port.as_deref(),
                    &mut detail,
                )
                .await?;
                if !tenant_read {
                    super::detail::conceal_participants(&mut detail, actor);
                }
                Ok((
                    detail,
                    vec![audit(
                        org,
                        actor,
                        if next_decision == StepDecision::Returned {
                            "org_change.step.return"
                        } else {
                            "org_change.step.decide"
                        },
                        "org_change_approval_step",
                        step_id.to_string(),
                        now,
                    )?
                    .with_snapshots(
                        None,
                        Some(serde_json::json!({
                            "decision": next_decision.as_db(),
                            "acted_as_delegate_for": acted_as_delegate_for,
                        })),
                    )],
                ))
            })
        })
        .await
    }

    pub(crate) async fn record_freeze_refusal(
        &self,
        org: OrgId,
        actor: UserId,
        id: Uuid,
        action: &str,
        outcome: Result<OrgChangeDetail, PgOrgChangeError>,
    ) -> Result<OrgChangeDetail, PgOrgChangeError> {
        let Err(PgOrgChangeError::Frozen(refusal)) = &outcome else {
            return outcome;
        };
        let event = audit(
            org,
            actor,
            action,
            "org_change_request",
            id.to_string(),
            OffsetDateTime::now_utc(),
        )?
        .with_classification(AuditClassification {
            badges: None,
            anomaly: Some(true),
            reason: Some(refusal.message.clone()),
        });
        with_audit(&self.pool, event, |_tx| {
            Box::pin(async { Ok::<(), PgOrgChangeError>(()) })
        })
        .await?;
        outcome
    }
}
