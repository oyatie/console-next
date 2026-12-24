use super::open_changes::{Told, warn_of_open_changes};
use super::submission::{
    confirmed, line_blocker, line_in_tx, planned_views, receipt, routed_in_tx,
};
use crate::*;
use console_platform_authz::Feature;

impl PgOrgChangeStore {
    /// Preflight is a READ. It computes the receipt and returns it, and it
    /// persists NOTHING — no `PRECHECKED` status flip, no `org_change_events`
    /// row, no audit row, no column rewrite. `submit` recomputes the same
    /// receipt inside its own transaction and is the only writer, so there is
    /// no stored receipt that can disagree with the state at submit time.
    ///
    /// The request row is still read under a `SELECT ... FOR UPDATE` so the
    /// receipt is computed against a state no concurrent draft edit can shift
    /// mid-scan; the lock is released by the read transaction's commit.
    pub async fn preflight(
        &self,
        actor: UserId,
        id: Uuid,
        confined: bool,
    ) -> Result<OrgChangeDetail, PgOrgChangeError> {
        let org = current_org().map_err(KernelError::from)?;
        let now = OffsetDateTime::now_utc();
        let employment_transfer = self.employment_transfer();
        let org_unit_write = self.org_unit_write.clone();
        let placed_facts = self.placed_facts.clone();
        let policies = self.releases.policies;
        with_org_conn(&self.pool, org, |tx| {
            Box::pin(async move {
                let (mut request, access) =
                    super::draft_admission::lock(tx, org, actor, id).await?;
                super::draft_admission::require(&access, org, actor, &request.target)?;
                super::draft_admission::require_proposal(&access, org, actor, &request.proposal)?;
                if !request.status.is_draft_editable() {
                    return Err(KernelError::conflict(
                        "preflight runs only on a DRAFT, PRECHECKED, or RETURNED request",
                    )
                    .into());
                }
                // Submitted now, a date that has passed becomes today's.
                request.effective_date = request.effective_date.max(today_kst());
                let concealed = confined && confined_people(&access)?.is_some();
                let routed = routed_in_tx(tx, org, request.effective_date, false).await?;
                let openable = access
                    .visible_employees(Feature::EmployeeDirectoryRead.as_str())
                    .map_err(|e| KernelError::internal(format!("people scope unavailable: {e}")))?;
                let mut report = compute_preflight(
                    tx,
                    org,
                    request.kind,
                    &request.target,
                    &request.proposal,
                    request.effective_date,
                    now,
                    Some(&openable),
                )
                .await?;
                let ports = (
                    employment_transfer.as_deref(),
                    org_unit_write.as_deref(),
                    placed_facts.as_deref(),
                );
                let run = (org, actor, now);
                let seen = (routed, Some(&openable));
                dry_run_apply(tx, run, id, &request, ports, seen, &mut report).await?;
                let told = if concealed {
                    Told::Within(&access)
                } else {
                    Told::Everything
                };
                warn_of_open_changes(tx, org, id, &request.proposal, told, &mut report).await?;
                let mut steps = None;
                if routed {
                    let nodes = request.nodes(&access, org)?;
                    match line_in_tx(tx, org, &request, &nodes, policies).await {
                        Ok(line) => {
                            report.passed.push("APPROVAL_LINE".to_owned());
                            steps = Some(line);
                        }
                        Err(PgOrgChangeError::Domain(refusal)) => {
                            report.blockers.push(line_blocker(refusal)?);
                        }
                        Err(error) => return Err(error),
                    }
                }
                report.receipt = Some(receipt(&request, &report, steps.as_deref()));
                let (site_count, team_count) = proposal_stats(&request.target, &request.proposal);
                let mut detail = require_detail(tx, id).await?;
                // The receipt and the counts derived from it are reported, not
                // stored; the persisted columns keep whatever the last WRITE
                // (create/update_draft/submit) left there.
                detail.summary.headcount = report.headcount;
                detail.summary.site_count = site_count;
                detail.summary.team_count = team_count;
                detail.preflight = Some(report);
                if concealed {
                    super::detail::conceal_participants(&mut detail, actor);
                }
                detail.planned_steps = match &steps {
                    Some(steps) => Some(planned_views(tx, steps, !concealed).await?),
                    None => None,
                };
                Ok(detail)
            })
        })
        .await
    }

    /// Submit a draft. Under `approval.policy.org_structure = route` it goes
    /// IN_APPROVAL with the ordered steps (BW-01). Under `none` (decisions
    /// #26, the default) no step is created: it is APPROVED at once and, once
    /// its effective date has come, applied in the same transaction; a future-dated
    /// one waits as APPROVED for [`Self::effectuate`] on its effective date.
    pub async fn submit(
        &self,
        actor: UserId,
        id: Uuid,
    ) -> Result<OrgChangeDetail, PgOrgChangeError> {
        self.submit_checked(actor, id, SubmitCheck::default()).await
    }

    /// [`Self::submit`], going through only on what `check` says the drafter saw.
    pub async fn submit_checked(
        &self,
        actor: UserId,
        id: Uuid,
        check: SubmitCheck,
    ) -> Result<OrgChangeDetail, PgOrgChangeError> {
        let org = current_org().map_err(KernelError::from)?;
        let now = OffsetDateTime::now_utc();
        let employment_transfer = self.employment_transfer();
        let org_unit_write = self.org_unit_write.clone();
        let placed_facts = self.placed_facts.clone();
        let policies = self.releases.policies;
        let outcome = with_audits(&self.pool, org, move |tx| {
            Box::pin(async move {
                let (mut request, access) =
                    super::draft_admission::lock(tx, org, actor, id).await?;
                super::draft_admission::require(&access, org, actor, &request.target)?;
                super::draft_admission::require_drafter_of_returned(&request, actor)?;
                super::draft_admission::require_proposal(
                    &access,
                    org,
                    actor,
                    &request.proposal,
                )?;
                // Preflight persists nothing, so a request now reaches submit
                // as DRAFT. Rows written before that change are PRECHECKED on
                // disk and must keep working: both are accepted and the
                // receipt is recomputed below either way.
                if !request.status.is_draft_editable() {
                    return Err(KernelError::conflict(
                        "submit requires a DRAFT, PRECHECKED, or RETURNED request",
                    )
                    .into());
                }
                let run = (org, actor, now);
                request.effective_date =
                    super::dates::date_today_if_past(tx, run, id, request.effective_date).await?;
                let routed = routed_in_tx(tx, org, request.effective_date, true).await?;
                let next = if routed {
                    OrgChangeStatus::InApproval
                } else {
                    OrgChangeStatus::Approved
                };
                request.status.can_transition_to(next)?;
                // Fresh, in-transaction recheck: a stored receipt can go stale
                // between preflight and submit; the current state decides.
                let mut report = compute_preflight(
                    tx,
                    org,
                    request.kind,
                    &request.target,
                    &request.proposal,
                    request.effective_date,
                    now,
                    None,
                )
                .await?;
                let ports = (
                    employment_transfer.as_deref(),
                    org_unit_write.as_deref(),
                    placed_facts.as_deref(),
                );
                let seen = (routed, None);
                dry_run_apply(tx, run, id, &request, ports, seen, &mut report).await?;
                let told = Told::Count;
                warn_of_open_changes(tx, org, id, &request.proposal, told, &mut report).await?;
                if !report.blockers.is_empty() {
                    tracing::warn!(request = %id, codes = ?report.blockers.iter().map(|b| &b.code).collect::<Vec<_>>(), "org change submit refused by preflight");
                    return Err(PgOrgChangeError::PreflightBlocked(
                        report.blockers.iter().map(|b| b.code.clone()).collect(),
                    ));
                }
                let steps = if routed {
                    let nodes = request.nodes(&access, org)?;
                    report.passed.push("APPROVAL_LINE".to_owned());
                    Some(line_in_tx(tx, org, &request, &nodes, policies).await?)
                } else {
                    None
                };
                let shown = receipt(&request, &report, steps.as_deref());
                report.acknowledged = confirmed(&check, &shown, &report)?;
                let (site_count, team_count) = proposal_stats(&request.target, &request.proposal);
                store_preflight(tx, id, &report, next, site_count, team_count, now).await?;
                if let Some(steps) = &steps {
                    super::approval_policy::insert_round_steps_in_tx(tx, org, id, steps).await?;
                }
                insert_event(
                    tx,
                    org,
                    id,
                    actor,
                    "submit",
                    Some(request.status),
                    Some(next),
                    (!routed).then_some("approval.policy=none"),
                    now,
                )
                .await?;
                let mut submitted = audit(
                    org,
                    actor,
                    "org_change.submit",
                    "org_change_request",
                    id.to_string(),
                    now,
                )?;
                if !report.acknowledged.is_empty() {
                    let confirmed = serde_json::json!({ "acknowledged": report.acknowledged });
                    submitted = submitted.with_snapshots(None, Some(confirmed));
                }
                let mut audits = vec![submitted];
                if !routed && today_kst() >= request.effective_date {
                    let approved = lock_request(tx, id).await?;
                    audits.extend(
                        effectuate_in_tx(
                            tx,
                            (org, actor, now, today_kst()),
                            id,
                            &approved,
                            employment_transfer.as_deref(),
                            org_unit_write.as_deref(),
                        )
                        .await?,
                    );
                }
                let mut detail = require_detail(tx, id).await?;
                if check.confined && confined_people(&access)?.is_some() {
                    super::detail::conceal_participants(&mut detail, actor);
                }
                Ok((detail, audits))
            })
        })
        .await;
        self.record_freeze_refusal(org, actor, id, "org_change.submit.refused", outcome)
            .await
    }
}
