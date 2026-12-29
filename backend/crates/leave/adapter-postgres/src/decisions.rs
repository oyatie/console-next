use super::*;
pub use console_leave_application::DecideLeaveRequestCommand;
use console_leave_domain::LeaveChargeEvidence;
use console_platform_db::period_lock::{lock_attendance_month, lock_period_lock_key};
use console_platform_db::{PeriodLockDomain, mark_person_busy};

#[path = "other_days.rs"]
pub mod other_days;
#[path = "own_request.rs"]
pub mod own_request;
#[path = "decision_scope.rs"]
pub(crate) mod scope;
pub use scope::{DecisionScope, readers};

/// What the work schedule and the holidays charge a request for its days as they stand now.
pub enum CurrentCharge {
    Days(Box<LeaveChargeEvidence>),
    /// None of the days is worked any more, so there is nothing to charge or approve.
    NoWorkday,
    /// The schedule cannot say yet.
    Unknown,
}

impl CurrentCharge {
    /// # Errors
    /// Whatever kept the calendar from being read.
    pub fn of(assessed: Result<LeaveChargeAssessment, KernelError>) -> Result<Self, KernelError> {
        match assessed {
            Ok(LeaveChargeAssessment::Resolved { evidence }) => Ok(Self::Days(Box::new(evidence))),
            Ok(LeaveChargeAssessment::ReviewRequired { .. }) => Ok(Self::Unknown),
            Err(error) if error.code == Some("leave_no_scheduled_workdays") => Ok(Self::NoWorkday),
            Err(error) => Err(error),
        }
    }

    /// The charge in millionths of a day, where the schedule can say.
    #[must_use]
    pub fn micros(&self) -> Option<i64> {
        match self {
            Self::Days(evidence) => Some(evidence.total_micros()),
            Self::NoWorkday => Some(0),
            Self::Unknown => None,
        }
    }
}

impl PgLeaveStore {
    /// Decide on the charge the request carries. An approval stops when the days cost something else
    /// by now: this caller was never shown that.
    pub async fn decide(
        &self,
        command: DecideLeaveRequestCommand,
    ) -> Result<LeaveRequestView, PgLeaveError> {
        if command.decision.writes_ledger() {
            let org = current_org().map_err(KernelError::from)?;
            let request = self
                .fetch_decidable_request(org, command.request_id, command.decider)
                .await?;
            let computed =
                request.charge_resolution_origin == Some(LeaveChargeResolutionOrigin::Automated);
            if computed && request.status == LeaveStatus::Pending {
                let query = charge_query(org, &request);
                let now =
                    CurrentCharge::of(self.work_calendar.resolve_charge(query).await)?.micros();
                if now.is_some() && now != request.charge_units.map(LeaveUnits::micros) {
                    return Err(PgLeaveError::ChargeReviewRequired(Vec::new()));
                }
            }
        }
        self.decide_as_shown(command, None).await
    }

    /// Decide on the charge the decider was shown: `shown` where the request carries another, and where
    /// nobody can say what its days cost.
    pub async fn decide_as_shown(
        &self,
        command: DecideLeaveRequestCommand,
        shown: Option<CurrentCharge>,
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
        // No charge can be recorded for no days or unknown ones, so the decision itself is told.
        let uncharged = match shown {
            Some(CurrentCharge::NoWorkday) => Some("no_workday"),
            Some(CurrentCharge::Unknown) => Some("unknown"),
            _ => None,
        };
        let charge = shown_charge(&charge_query(org, &existing), shown)?;
        let mut tx = self.command_pool()?.begin().await?;
        sqlx::query("SELECT set_config('app.current_org',$1,true)")
            .bind(org.to_string())
            .execute(tx.as_mut())
            .await?;
        if decision.writes_ledger() {
            sqlx::query("SELECT leave_api.lock_request_person($1,$2)")
                .bind(org.as_uuid())
                .bind(request_id.as_uuid())
                .execute(tx.as_mut())
                .await
                .inspect_err(mark_person_busy)?;
            lock_periods(&mut tx, org, existing.start_date, existing.end_date).await?;
        }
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
        if let Some(origin) = uncharged {
            charge_origin(&mut tx, origin).await?;
        }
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

/// What a close of any of the days takes before it writes: each attendance month, then the payroll
/// key. An approval that has them sees a close that went first, and goes first otherwise. The person
/// is locked before them, as every change of a person does.
async fn lock_periods(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: OrgId,
    start: Date,
    end: Date,
) -> Result<(), PgLeaveError> {
    let mut month = start.replace_day(1).map_err(|_| invalid_month())?;
    while month <= end {
        lock_attendance_month(tx, *org.as_uuid(), month).await?;
        month = (month + time::Duration::days(31))
            .replace_day(1)
            .map_err(|_| invalid_month())?;
    }
    lock_period_lock_key(tx, PeriodLockDomain::Payroll, *org.as_uuid()).await?;
    Ok(())
}

fn invalid_month() -> KernelError {
    KernelError::internal("leave dates name no calendar month")
}

fn charge_query(org: OrgId, request: &LeaveRequestView) -> ResolveLeaveChargeQuery {
    ResolveLeaveChargeQuery {
        org_id: org,
        branch_id: request.branch_id,
        subject_employee_id: request.subject_employee_id,
        leave_type: request.leave_type,
        start_date: request.start_date,
        end_date: request.end_date,
        partial_day_period: request.partial_day_period,
        as_of: request.created_at,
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
    charge_origin(tx, "schedule").await?;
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

async fn charge_origin(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    origin: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT set_config('app.leave_charge_origin',$1,true)")
        .bind(origin)
        .execute(tx.as_mut())
        .await?;
    Ok(())
}

/// The JSON a charge is stored from: the per-day charges and the revisions they were read at.
/// Nothing where no day is charged.
fn shown_charge(
    request: &ResolveLeaveChargeQuery,
    shown: Option<CurrentCharge>,
) -> Result<Option<[serde_json::Value; 4]>, PgLeaveError> {
    let Some(CurrentCharge::Days(evidence)) = shown else {
        return Ok(None);
    };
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
    Ok(Some([
        serde_json::to_value(&snapshot.date_charges).map_err(failed)?,
        serde_json::to_value(&snapshot.calendar_revision_ref).map_err(failed)?,
        serde_json::to_value(&snapshot.policy_revision_ref).map_err(failed)?,
        serde_json::to_value(&snapshot.supporting_source_refs).map_err(failed)?,
    ]))
}

/// What filing stores of a charge: why nobody can say it yet, or the days and the revisions they were
/// read at.
pub(super) fn filed_charge(
    request: &ResolveLeaveChargeQuery,
    assessment: LeaveChargeAssessment,
) -> Result<(Vec<String>, Option<[serde_json::Value; 4]>), PgLeaveError> {
    match assessment {
        LeaveChargeAssessment::ReviewRequired { reasons } if reasons.is_empty() => Err(
            KernelError::internal("work-calendar adapter returned review-required without reasons")
                .into(),
        ),
        LeaveChargeAssessment::ReviewRequired { reasons } => {
            let reasons = reasons.into_iter().map(|r| r.as_str().to_owned());
            Ok((reasons.collect(), None))
        }
        LeaveChargeAssessment::Resolved { evidence }
            if evidence.home_branch_id != request.branch_id =>
        {
            Err(KernelError::conflict(
                "work-calendar evidence does not match the pinned home branch",
            )
            .into())
        }
        // The database repeats the shape and total checks, and derives the total, version and digest.
        LeaveChargeAssessment::Resolved { evidence } => {
            let shown = Some(CurrentCharge::Days(Box::new(evidence)));
            Ok((Vec::new(), shown_charge(request, shown)?))
        }
    }
}
