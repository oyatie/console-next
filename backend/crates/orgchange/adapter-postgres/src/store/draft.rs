use crate::*;

impl PgOrgChangeStore {
    pub async fn update_draft(
        &self,
        actor: UserId,
        id: Uuid,
        patch: DraftPatch,
    ) -> Result<OrgChangeDetail, PgOrgChangeError> {
        if let Some(reason) = &patch.reason {
            bounded_text(reason, "reason", 4000)?;
        }
        if let Some(proposal) = &patch.proposal {
            validate_proposal(proposal)?;
        }
        if let Some(date) = patch.effective_date
            && date < today_kst()
        {
            return Err(
                KernelError::validation("effectiveDate must be today or later (KST)").into(),
            );
        }
        let org = current_org().map_err(KernelError::from)?;
        let now = OffsetDateTime::now_utc();
        let (people, units) = (self.employment_transfer(), self.org_unit_write.clone());
        let placed_facts = self.placed_facts.clone();

        with_audits(&self.pool, org, |tx| {
            Box::pin(async move {
                let (request, access) = super::draft_admission::lock(tx, org, actor, id).await?;
                super::draft_admission::require(&access, org, actor, &request.target)?;
                super::draft_admission::require_drafter_of_returned(&request, actor)?;
                super::draft_admission::require_proposal(
                    &access,
                    org,
                    actor,
                    patch.proposal.as_deref().unwrap_or(&request.proposal),
                )?;
                if let Some(expected) = patch.expected_version.as_deref() {
                    let timestamp: OffsetDateTime = sqlx::query_scalar(
                        "SELECT greatest(r.updated_at, max(s.decided_at)) FROM org_change_requests r \
                         LEFT JOIN org_change_approval_steps s ON s.request_id = r.id \
                         WHERE r.id = $1 GROUP BY r.updated_at",
                    )
                    .bind(id)
                    .fetch_one(tx.as_mut())
                    .await?;
                    let version = console_orgchange_domain::decision_version(timestamp, None);
                    if expected != version {
                        return Err(PgOrgChangeError::StaleVersion(version));
                    }
                }
                // Scheduled-change edit: a scheduled change moves its date or reason.
                if request.status == OrgChangeStatus::Approved {
                    let holds_apply = super::draft_admission::allows(
                        &access,
                        org,
                        actor,
                        console_platform_authz::Feature::OrgChangeApply,
                        &request.target,
                    )?;
                    may_touch_scheduled(tx, org, &request, holds_apply).await?;
                    let ports = (
                        people.as_deref(),
                        units.as_deref(),
                        placed_facts.as_deref(),
                    );
                    let run = (org, actor, now);
                    let (checked, audits) =
                        reschedule_in_tx(tx, run, id, &request, &patch, ports).await?;
                    let mut detail = require_detail(tx, id).await?;
                    // Answered, not stored: the record keeps what its submission was checked on.
                    detail.preflight = checked.or(detail.preflight);
                    return Ok((detail, audits));
                }
                if !request.status.is_draft_editable() {
                    return Err(KernelError::conflict(
                        "only a DRAFT, PRECHECKED, or RETURNED request can be edited",
                    )
                    .into());
                }
                if let Some(proposal) = &patch.proposal {
                    require_org_unit_refs_visible(tx, org, proposal).await?;
                }
                let proposal_json = match &patch.proposal {
                    Some(proposal) => Some(
                        serde_json::to_value(proposal)
                            .map_err(|_| KernelError::internal("proposal serialization failed"))?,
                    ),
                    None => None,
                };
                sqlx::query(
                    "UPDATE org_change_requests SET \
                     kind = COALESCE($2, kind), \
                     effective_date = COALESCE($3, effective_date), \
                     reason = COALESCE($4, reason), \
                     proposal = COALESCE($5, proposal), \
                     status = 'DRAFT', updated_at = $6 \
                     WHERE id = $1",
                )
                .bind(id)
                .bind(patch.kind.map(OrgChangeKind::as_db))
                .bind(patch.effective_date)
                .bind(patch.reason.as_deref())
                .bind(proposal_json)
                .bind(now)
                .execute(tx.as_mut())
                .await?;
                insert_event(
                    tx,
                    org,
                    id,
                    actor,
                    "draft.update",
                    Some(request.status),
                    Some(OrgChangeStatus::Draft),
                    None,
                    now,
                )
                .await?;
                let detail = require_detail(tx, id).await?;
                Ok((
                    detail,
                    vec![audit(
                        org,
                        actor,
                        "org_change.draft.update",
                        "org_change_request",
                        id.to_string(),
                        now,
                    )?],
                ))
            })
        })
        .await
    }
}
