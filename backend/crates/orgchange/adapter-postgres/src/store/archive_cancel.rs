use crate::*;

impl PgOrgChangeStore {
    pub async fn archive(
        &self,
        actor: UserId,
        id: Uuid,
    ) -> Result<OrgChangeDetail, PgOrgChangeError> {
        let org = current_org().map_err(KernelError::from)?;
        let now = OffsetDateTime::now_utc();
        let employment_transfer = self.employment_transfer();
        let org_unit_write = self.org_unit_write.clone();
        let outcome = with_audits(&self.pool, org, move |tx| {
            Box::pin(async move {
                let request = lock_request(tx, id).await?;
                let apply = console_platform_authz::Feature::OrgChangeApply;
                super::apply_reach::require(tx, org, actor, apply, &request).await?;
                if request.status != OrgChangeStatus::Settling {
                    return Err(
                        KernelError::conflict("only a SETTLING request can be archived").into(),
                    );
                }
                request
                    .status
                    .can_transition_to(OrgChangeStatus::Archived)?;
                let unsettled: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM org_change_settlement_items \
                     WHERE request_id = $1 AND done = false",
                )
                .bind(id)
                .fetch_one(tx.as_mut())
                .await?;
                if unsettled > 0 {
                    return Err(KernelError::conflict(
                        "unsettled items remain; complete every settlement item first",
                    )
                    .into());
                }
                // A legacy SETTLING abolition (stored before org-05 applied
                // abolition on its effective date): the deferred ops run now,
                // inside this one tx; the referential guards re-verify
                // (settlement must have actually cleared the dependents, or
                // this rolls back with a conflict).
                let mut audits = apply_ops(
                    tx,
                    (org, actor, now),
                    id,
                    &request,
                    employment_transfer.as_deref(),
                    org_unit_write.as_deref(),
                )
                .await?
                .audits;
                sqlx::query(
                    "UPDATE org_change_requests SET status = 'ARCHIVED', updated_at = $2 \
                     WHERE id = $1",
                )
                .bind(id)
                .bind(now)
                .execute(tx.as_mut())
                .await?;
                insert_event(
                    tx,
                    org,
                    id,
                    actor,
                    "archive",
                    Some(OrgChangeStatus::Settling),
                    Some(OrgChangeStatus::Archived),
                    None,
                    now,
                )
                .await?;
                audits.push(audit(
                    org,
                    actor,
                    "org_change.archive",
                    "org_change_request",
                    id.to_string(),
                    now,
                )?);
                let detail = require_detail(tx, id).await?;
                Ok((detail, audits))
            })
        })
        .await;
        self.record_freeze_refusal(org, actor, id, "org_change.archive.refused", outcome)
            .await
    }

    pub async fn cancel(
        &self,
        actor: UserId,
        id: Uuid,
        reason: String,
        confined: bool,
    ) -> Result<OrgChangeDetail, PgOrgChangeError> {
        let reason = Some(reason).filter(|reason| !reason.trim().is_empty());
        if let Some(reason) = &reason {
            bounded_text(reason, "reason", 4000)?;
        }
        let org = current_org().map_err(KernelError::from)?;
        with_audits(&self.pool, org, |tx| {
            Box::pin(async move {
                let (request, access) = super::draft_admission::lock(tx, org, actor, id).await?;
                super::cancel_admission::admit(tx, org, actor, &request, &access, confined).await?;
                request
                    .status
                    .can_transition_to(OrgChangeStatus::Cancelled)?;
                // Withdrawn from approval by whoever administers org changes: its drafter is
                // told why, the only place the reason is sent to someone.
                let told = (request.status == OrgChangeStatus::InApproval
                    && request.drafted_by != *actor.as_uuid())
                .then_some(request.drafted_by);
                if told.is_some() && reason.is_none() {
                    return Err(KernelError::validation(
                        "withdrawing another drafter's change needs a reason",
                    )
                    .with_code("org_change.refuse.reason_required")
                    .into());
                }
                let now = OffsetDateTime::now_utc();
                sqlx::query(
                    "UPDATE org_change_requests SET status = 'CANCELLED', updated_at = $2 \
                     WHERE id = $1",
                )
                .bind(id)
                .bind(now)
                .execute(tx.as_mut())
                .await?;
                insert_event(
                    tx,
                    org,
                    id,
                    actor,
                    "cancel",
                    Some(request.status),
                    Some(OrgChangeStatus::Cancelled),
                    reason.as_deref(),
                    now,
                )
                .await?;
                if let (Some(drafter), Some(reason)) = (told, &reason) {
                    sqlx::query(
                        "INSERT INTO notifications (org_id, recipient_user_id, category, body, link, dedup_key) \
                         VALUES ($1, $2, 'org_change.withdrawn', $3, \
                         jsonb_build_object('type', 'object', 'kind', 'org_change', 'id', $4::uuid::text), $5) \
                         ON CONFLICT DO NOTHING",
                    )
                    .bind(*org.as_uuid())
                    .bind(drafter)
                    .bind(notice_body(reason))
                    .bind(id)
                    .bind(format!("org_change.withdrawn:{id}"))
                    .execute(tx.as_mut())
                    .await?;
                }
                let detail = require_detail(tx, id).await?;
                let record = audit(
                    org,
                    actor,
                    "org_change.cancel",
                    "org_change_request",
                    id.to_string(),
                    now,
                )?
                .with_snapshots(
                    Some(serde_json::json!({ "status": request.status.as_db() })),
                    Some(serde_json::json!({ "status": "CANCELLED", "drafted_by": request.drafted_by })),
                );
                Ok((detail, vec![record]))
            })
        })
        .await
    }
}

/// A notification body holds 2000 characters: a longer reason is cut to fit, with an ellipsis.
/// The change itself keeps the whole reason.
fn notice_body(reason: &str) -> String {
    const MAX: usize = 2000;
    let reason = reason.trim();
    if reason.chars().count() <= MAX {
        return reason.to_owned();
    }
    let mut cut: String = reason.chars().take(MAX - 1).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}
