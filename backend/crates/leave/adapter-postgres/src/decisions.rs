use super::*;
pub use console_leave_application::DecideLeaveRequestCommand;
use console_leave_domain::LeaveChargeEvidence;

#[path = "decision_scope.rs"]
pub(crate) mod scope;
pub use scope::DecisionScope;

impl PgLeaveStore {
    pub async fn decide(
        &self,
        command: DecideLeaveRequestCommand,
    ) -> Result<LeaveRequestView, PgLeaveError> {
        self.decide_as_shown(command, None).await
    }

    /// The charge the work schedule gives a request that was filed without one, or `None` while
    /// the schedule still cannot say.
    pub async fn projected_charge(
        &self,
        query: ResolveLeaveChargeQuery,
    ) -> Result<Option<LeaveChargeEvidence>, PgLeaveError> {
        match self.work_calendar.resolve_charge(query).await {
            Ok(LeaveChargeAssessment::Resolved { evidence }) => Ok(Some(evidence)),
            Ok(LeaveChargeAssessment::ReviewRequired { .. }) => Ok(None),
            // No working day in the range: nothing to charge, so nothing to approve.
            Err(error) if error.code == Some("leave_no_scheduled_workdays") => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Decide with the charge the decider was shown, for a request that carries none of its own.
    pub async fn decide_as_shown(
        &self,
        command: DecideLeaveRequestCommand,
        shown: Option<LeaveChargeEvidence>,
    ) -> Result<LeaveRequestView, PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let request_id = command.request_id;
        let decider = command.decider;

        let existing = self
            .fetch_decidable_request(org, request_id, decider)
            .await?;
        if existing.status != LeaveStatus::Pending {
            return Err(KernelError::conflict(format!(
                "leave request is already {} and cannot be decided again",
                existing.status.as_str()
            ))
            .into());
        }
        if let Some(expected_version) = command.expected_version
            && existing.request_version != expected_version
        {
            return Err(PgLeaveError::ConcurrentModification);
        }

        let decision = command.decision;
        let charge = shown
            .map(|evidence| charge_json(&existing, evidence))
            .transpose()?;
        let mut tx = self.command_pool()?.begin().await?;
        sqlx::query("SELECT set_config('app.current_org',$1,true)")
            .bind(org.to_string())
            .execute(tx.as_mut())
            .await?;
        if let Some(refusal) =
            console_platform_authz::cedar_pbac::actions::independent_people::refusal_in_tx(
                tx.as_mut(),
                Some(*existing.requester_user_id.as_uuid()),
                *decider.as_uuid(),
            )
            .await
        {
            return Err(KernelError::forbidden(
                "leave decisions require two bound, distinct natural persons",
            )
            .with_code(refusal.code(
                "leave.refuse.identity_unbound",
                "leave_decide_requester_forbidden",
            ))
            .into());
        }
        if decision.writes_ledger() && existing.charge_resolved_by == Some(decider) {
            return Err(KernelError::forbidden(
                "leave charge resolver cannot approve the same request",
            )
            .with_code("leave_decide_resolver_forbidden")
            .into());
        }

        console_platform_db::command_outcomes::execution::bind(&mut tx).await?;
        let expected_version = match charge {
            Some(charge) => {
                Some(record_charge(&mut tx, org, &command, existing.request_version, charge).await?)
            }
            None => command.expected_version,
        };
        let row = sqlx::query(
            "SELECT * FROM leave_api.decide_request(\
             $1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(org.as_uuid())
        .bind(request_id.as_uuid())
        .bind(decider.as_uuid())
        .bind(expected_version)
        .bind(decision.as_str())
        .bind(command.comment)
        .bind(command.trace.trace_id())
        .bind(command.trace.span_id())
        .fetch_one(tx.as_mut())
        .await
        .map_err(map_leave_command_sqlx)?;
        tx.commit().await?;
        let outcome: String = row.try_get("outcome")?;
        if outcome == "charge_review_required" {
            return Err(PgLeaveError::ChargeReviewRequired(
                existing.charge_review_reasons,
            ));
        }
        if outcome != "decided" {
            return Err(PgLeaveError::Domain(KernelError::internal(
                "leave decision routine returned an unknown outcome",
            )));
        }
        self.fetch_request(org, request_id).await?.ok_or_else(|| {
            PgLeaveError::Domain(KernelError::internal(
                "leave command committed but decided request was not readable",
            ))
        })
    }
}

/// Records the charge the work schedule gives, as computed rather than as the decider's own, in the
/// transaction that approves it. Returns the version the approval then expects.
async fn record_charge(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: OrgId,
    command: &DecideLeaveRequestCommand,
    current_version: i64,
    [days, calendar, policy, sources]: [serde_json::Value; 4],
) -> Result<i64, PgLeaveError> {
    sqlx::query("SELECT set_config('app.leave_charge_origin','schedule',true)")
        .execute(tx.as_mut())
        .await?;
    sqlx::query_scalar(
        "SELECT request_version FROM leave_api.resolve_charge($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(org.as_uuid())
    .bind(command.request_id.as_uuid())
    .bind(command.decider.as_uuid())
    .bind(command.expected_version.unwrap_or(current_version))
    .bind(days)
    .bind(calendar)
    .bind(policy)
    .bind(sources)
    .bind(command.trace.trace_id())
    .bind(command.trace.span_id())
    .fetch_one(tx.as_mut())
    .await
    .map_err(map_leave_command_sqlx)
}

/// The JSON a charge is stored from: the per-day charges and the revisions they were read at.
fn charge_json(
    request: &LeaveRequestView,
    evidence: LeaveChargeEvidence,
) -> Result<[serde_json::Value; 4], PgLeaveError> {
    let snapshot = canonical_snapshot(
        request.branch_id,
        request.leave_type,
        request.partial_day_period,
        request.start_date,
        request.end_date,
        evidence.date_charges,
        evidence.calendar_revision_ref,
        evidence.policy_revision_ref,
        evidence.supporting_source_refs,
    )?;
    let failed = |error: serde_json::Error| KernelError::internal(error.to_string());
    Ok([
        serde_json::to_value(&snapshot.date_charges).map_err(failed)?,
        serde_json::to_value(&snapshot.calendar_revision_ref).map_err(failed)?,
        serde_json::to_value(&snapshot.policy_revision_ref).map_err(failed)?,
        serde_json::to_value(&snapshot.supporting_source_refs).map_err(failed)?,
    ])
}
