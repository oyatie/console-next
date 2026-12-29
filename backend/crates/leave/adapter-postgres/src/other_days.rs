// SPDX-License-Identifier: LicenseRef-Proprietary
//! Another day for leave that still waits: an approver asks once, the applicant keeps their days or
//! moves, and nothing is decided by either. New days take as many workdays as the leave they replace.
use super::*;
use time::Duration;

/// What an approver asked of the applicant of a `leave_requests` row, as [`console_leave_application::OtherDaysAsked`].
pub const OTHER_DAYS_SQL: &str = "CASE WHEN other_days_asked_at IS NOT NULL THEN jsonb_build_object(\
     'asked_by', (SELECT a.display_name FROM person_accounts_current a WHERE a.id = other_days_asked_by), \
     'start_date', other_days_start, 'end_date', other_days_end, 'message', other_days_message, \
     'kept', other_days_kept_at IS NOT NULL) END";

/// How much longer than the leave it replaces a span may get while its workdays are looked for.
const REACH: Duration = Duration::days(60);

/// The days that begin on a day somebody chose, with what filing them would store.
struct OtherDays {
    query: ResolveLeaveChargeQuery,
    assessment: LeaveChargeAssessment,
}

impl OtherDays {
    /// The charge in millionths of a day, where the schedule can say.
    fn micros(&self) -> Option<i64> {
        match &self.assessment {
            LeaveChargeAssessment::Resolved { evidence } => Some(evidence.total_micros()),
            LeaveChargeAssessment::ReviewRequired { .. } => None,
        }
    }
}

pub struct AskOtherDaysCommand {
    pub request_id: LeaveRequestId,
    pub asker: UserId,
    /// The request as the asker was shown it.
    pub expected_version: i64,
    pub suggested: Option<(Date, Date)>,
    pub message: Option<String>,
    pub trace: console_kernel_core::TraceContext,
}

pub struct MoveLeaveRequestCommand {
    pub request_id: LeaveRequestId,
    pub requester: UserId,
    pub days: (Date, Date),
    pub idempotency_key: uuid::Uuid,
    pub trace: console_kernel_core::TraceContext,
}

/// The scheduled workdays of an assessed span; nothing where the schedule cannot say.
fn workdays(assessment: &LeaveChargeAssessment) -> Option<Vec<Date>> {
    let LeaveChargeAssessment::Resolved { evidence } = assessment else {
        return None;
    };
    let scheduled = evidence
        .date_charges
        .iter()
        .filter(|day| matches!(day.obligation, WorkObligation::Scheduled { .. }));
    Some(scheduled.map(|day| day.date).collect())
}

fn no_workday() -> PgLeaveError {
    KernelError::validation("the leave would not begin on a workday")
        .with_code("leave_no_scheduled_workdays")
        .into()
}

impl PgLeaveStore {
    /// The days from `start` that take as many workdays as `request`; as many days, where the schedule
    /// cannot say. A single day or a half one is one day.
    async fn other_days(
        &self,
        org: OrgId,
        request: &LeaveRequestView,
        start: Date,
    ) -> Result<OtherDays, PgLeaveError> {
        let mut query = charge_query(org, request);
        let length = request.end_date - request.start_date;
        let wanted = if length.is_zero() {
            None
        } else {
            match self.work_calendar.resolve_charge(query.clone()).await {
                Ok(now) => workdays(&now).map(|days| days.len()),
                // Nobody works the days any more, so there is no number of workdays to keep.
                Err(error) if error.code == Some("leave_no_scheduled_workdays") => None,
                Err(error) => return Err(error.into()),
            }
        };
        (query.start_date, query.end_date) = (start, start + length);
        loop {
            let assessment = self.work_calendar.resolve_charge(query.clone()).await?;
            let (Some(wanted), Some(found)) = (wanted, workdays(&assessment)) else {
                return Ok(OtherDays { query, assessment });
            };
            if found.first() != Some(&start) {
                return Err(no_workday());
            }
            match found.get(wanted - 1) {
                Some(last) if *last == query.end_date => {
                    return Ok(OtherDays { query, assessment });
                }
                Some(last) => query.end_date = *last,
                None => {
                    let missing = i64::try_from(wanted - found.len()).unwrap_or(1);
                    query.end_date += Duration::days(missing);
                    if query.end_date - start > length + REACH {
                        return Err(no_workday());
                    }
                }
            }
        }
    }

    /// The days somebody was shown and now sends; refused when the schedule gives others by now.
    async fn days_as_shown(
        &self,
        org: OrgId,
        request: &LeaveRequestView,
        (start, end): (Date, Date),
    ) -> Result<OtherDays, PgLeaveError> {
        let days = self.other_days(org, request, start).await?;
        if days.query.end_date == end {
            Ok(days)
        } else {
            Err(PgLeaveError::ConcurrentModification)
        }
    }

    /// The last day of the leave if it began on `start`, for its applicant or whoever may decide it;
    /// refused as filing those days would be.
    pub async fn other_days_end(
        &self,
        id: LeaveRequestId,
        viewer: UserId,
        start: Date,
    ) -> Result<Date, PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let request = match self.fetch_request(org, id).await? {
            Some(own) if own.requester_user_id == viewer => own,
            _ => self.fetch_decidable_request(org, id, viewer).await?,
        };
        let days = self.other_days(org, &request, start).await?;
        self.command_row(
            sqlx::query("SELECT leave_api.check_other_days($1,$2,$3,$4,$5)")
                .bind(org.as_uuid())
                .bind(id.as_uuid())
                .bind(days.query.start_date)
                .bind(days.query.end_date)
                .bind(days.micros()),
        )
        .await?;
        Ok(days.query.end_date)
    }

    /// Asks the applicant whether another day would do. The request keeps waiting.
    pub async fn ask_other_days(&self, command: AskOtherDaysCommand) -> Result<(), PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let request = self
            .fetch_decidable_request(org, command.request_id, command.asker)
            .await?;
        let days = match command.suggested {
            Some(shown) => Some(self.days_as_shown(org, &request, shown).await?),
            None => None,
        };
        self.command_row(
            sqlx::query("SELECT leave_api.ask_other_days($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)")
                .bind(org.as_uuid())
                .bind(command.request_id.as_uuid())
                .bind(command.asker.as_uuid())
                .bind(command.expected_version)
                .bind(days.as_ref().map(|days| days.query.start_date))
                .bind(days.as_ref().map(|days| days.query.end_date))
                .bind(days.as_ref().and_then(OtherDays::micros))
                .bind(command.message)
                .bind(command.trace.trace_id())
                .bind(command.trace.span_id()),
        )
        .await?;
        Ok(())
    }

    /// The applicant's answer that their days stay.
    pub async fn keep_days(
        &self,
        request: LeaveRequestId,
        requester: UserId,
        trace: console_kernel_core::TraceContext,
    ) -> Result<(), PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        self.command_row(
            sqlx::query("SELECT leave_api.keep_days($1,$2,$3,$4,$5)")
                .bind(org.as_uuid())
                .bind(request.as_uuid())
                .bind(requester.as_uuid())
                .bind(trace.trace_id())
                .bind(trace.span_id()),
        )
        .await?;
        Ok(())
    }

    /// The applicant's answer that other days will do: takes the request back and files them, or neither.
    pub async fn move_request(
        &self,
        command: MoveLeaveRequestCommand,
    ) -> Result<LeaveRequestView, PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let (_, branch) = self.resolve_self_filing_context(command.requester).await?;
        let mut request = self
            .fetch_request(org, command.request_id)
            .await?
            .filter(|request| request.requester_user_id == command.requester)
            .ok_or_else(|| KernelError::not_found("leave request not found"))?;
        // The person may have moved since; the new days are filed where they work now.
        request.branch_id = branch;
        let days = self.days_as_shown(org, &request, command.days).await?;
        let micros = days.micros();
        let (reasons, charge) = filed_charge(&days.query, days.assessment)?;
        let resolved_at = charge.is_some().then_some(branch);
        let [date_charges, calendar, policy, sources] =
            charge.map_or_else(Default::default, |charge| charge.map(Some));
        let made = self
            .command_row(
                sqlx::query(
                    "SELECT leave_api.move_request(\
                     $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16) AS id",
                )
                .bind(org.as_uuid())
                .bind(command.request_id.as_uuid())
                .bind(LeaveRequestId::new().as_uuid())
                .bind(command.requester.as_uuid())
                .bind(days.query.start_date)
                .bind(days.query.end_date)
                .bind(reasons)
                .bind(resolved_at)
                .bind(date_charges)
                .bind(calendar)
                .bind(policy)
                .bind(sources)
                .bind(micros)
                .bind(command.idempotency_key)
                .bind(command.trace.trace_id())
                .bind(command.trace.span_id()),
            )
            .await?;
        let id = LeaveRequestId::from_uuid(made.try_get("id")?);
        self.fetch_request(org, id).await?.ok_or_else(|| {
            KernelError::internal("leave was moved but its new request was not readable").into()
        })
    }
}
