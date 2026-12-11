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
        self.decide_step_command(
            actor,
            id,
            step_id,
            StepDecisionCommand {
                approved,
                memo,
                ..Default::default()
            },
        )
        .await
    }

    pub async fn decide_step_command(
        &self,
        actor: UserId,
        id: Uuid,
        step_id: Uuid,
        command: StepDecisionCommand,
    ) -> Result<OrgChangeDetail, PgOrgChangeError> {
        let approved = command.approved;
        if let Some(memo) = &command.memo {
            bounded_text(memo, "memo", 2000)?;
        }
        let org = current_org().map_err(KernelError::from)?;
        let sole_holder_port = self.sole_holder_decision.clone();
        with_audits(&self.pool, org, |tx| {
            Box::pin(async move {
                let request = lock_request(tx, id).await?;
                super::decision_admission::admit(tx, org, actor, id, &request, &command).await?;
                if request.status != OrgChangeStatus::InApproval {
                    return Err(KernelError::conflict(
                        "approval decisions apply only while the request is IN_APPROVAL",
                    )
                    .into());
                }
                let step = sqlx::query(
                    "SELECT step_order, role_key, decision FROM org_change_approval_steps \
                     WHERE id = $1 AND request_id = $2 FOR UPDATE",
                )
                .bind(step_id)
                .bind(id)
                .fetch_optional(tx.as_mut())
                .await?
                .ok_or_else(|| KernelError::not_found("approval step was not found"))?;
                let step_order: i16 = step.try_get("step_order")?;
                let role_key: String = step.try_get("role_key")?;
                let decision =
                    StepDecision::from_db(step.try_get::<String, _>("decision")?.as_str())?;
                if decision != StepDecision::Pending {
                    return Err(KernelError::conflict("approval step is already decided").into());
                }
                let lowest_pending: Option<i16> = sqlx::query_scalar(
                    "SELECT min(step_order) FROM org_change_approval_steps \
                     WHERE request_id = $1 AND decision = 'PENDING'",
                )
                .bind(id)
                .fetch_one(tx.as_mut())
                .await?;
                if lowest_pending != Some(step_order) {
                    return Err(
                        KernelError::conflict("approval steps must be decided in order").into(),
                    );
                }

                let now = OffsetDateTime::now_utc();
                let exception = if let Some(assertion) = command.step_up.clone() {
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
                // Record the decision through gov_approvals so the DB-level
                // approver <> requester CHECK is the second SoD net.
                if exception.is_none() {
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

                let next_decision = if approved {
                    StepDecision::Approved
                } else {
                    StepDecision::Rejected
                };
                sqlx::query(
                    "UPDATE org_change_approval_steps SET decision = $2, decided_by = $3, \
                     decided_at = $4, memo = $5, sole_holder_exception_id = $6, \
                     reason_code = $7 WHERE id = $1",
                )
                .bind(step_id)
                .bind(next_decision.as_db())
                .bind(*actor.as_uuid())
                .bind(now)
                .bind(command.memo.as_deref())
                .bind(exception)
                .bind(command.reason_code.as_deref().filter(|_| !approved))
                .execute(tx.as_mut())
                .await?;
                if let Some(exception_id) = exception {
                    let candidate_branch_id = (request.target.kind == TargetKind::Branch)
                        .then(|| Uuid::parse_str(&request.target.target_ref).ok())
                        .flatten();
                    let entity_id = step_id.to_string();
                    let entity_id_for_work = entity_id.clone();
                    let drafted_by = request.drafted_by;
                    console_platform_db::run_best_effort_finding_tx(
                        tx,
                        "anomaly.self_approval",
                        "org_change_approval_step",
                        &entity_id,
                        |sp| {
                            Box::pin(async move {
                                if !console_platform_db::integrity_module_enabled_in_tx(sp, org)
                                    .await?
                                {
                                    return Ok(());
                                }
                                let branch_id = match candidate_branch_id {
                                    Some(candidate) => {
                                        let exists: bool = sqlx::query_scalar(
                                            "SELECT EXISTS(SELECT 1 FROM branches WHERE org_id = $1 AND id = $2)",
                                        )
                                        .bind(*org.as_uuid())
                                        .bind(candidate)
                                        .fetch_one(sp.as_mut())
                                        .await?;
                                        exists.then_some(candidate)
                                    }
                                    None => None,
                                };
                                console_platform_db::upsert_open_finding_tx(
                                    sp,
                                    org,
                                    console_platform_db::OpenFinding {
                                        detector_id: "anomaly.self_approval",
                                        entity_type: "org_change_approval_step",
                                        entity_id: &entity_id_for_work,
                                        branch_id,
                                        subject_user_id: Some(*actor.as_uuid()),
                                        score: 1.0,
                                        severity: "HIGH",
                                        evidence: serde_json::json!({
                                            "action": "org_change.step.decide",
                                            "request_id": id,
                                            "step_id": step_id,
                                            "drafted_by": drafted_by,
                                            "decided_by": actor,
                                            "exemption_reason": "sole_holder_step_up",
                                            "sole_holder_exception_id": exception_id,
                                        }),
                                    },
                                )
                                .await
                            })
                        },
                    )
                    .await;
                }

                let next_status = if approved {
                    let pending: i64 = sqlx::query_scalar(
                        "SELECT count(*) FROM org_change_approval_steps \
                         WHERE request_id = $1 AND decision = 'PENDING'",
                    )
                    .bind(id)
                    .fetch_one(tx.as_mut())
                    .await?;
                    if pending == 0 {
                        Some(OrgChangeStatus::Approved)
                    } else {
                        None
                    }
                } else {
                    Some(OrgChangeStatus::Rejected)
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
                insert_event(
                    tx,
                    org,
                    id,
                    actor,
                    "step.decide",
                    Some(request.status),
                    next_status,
                    Some(&format!("{role_key}:{}", next_decision.as_db())),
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
                Ok((
                    detail,
                    vec![audit(
                        org,
                        actor,
                        "org_change.step.decide",
                        "org_change_approval_step",
                        step_id.to_string(),
                        now,
                    )?],
                ))
            })
        })
        .await
    }

    /// Commit the §3.10-⑥ detection record for a freeze-window refusal.
    ///
    /// The refused business transaction rolled back and took every audit row
    /// inside it with it, so the attempt is recorded in its own transaction —
    /// otherwise a blocked apply would leave no trace that it was tried.
    /// Anything but a `Frozen` outcome passes through untouched.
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
