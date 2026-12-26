//! Postgres leave-request adapter.
//!
//! Tenant RLS confines reads; live Cedar facts admit managed writes at the employee's
//! placement. Requester/approver independence and resolver/approver separation remain
//! mandatory. Approval updates the exact leave ledger and request in one audited SQL
//! transaction through the isolated command connection.
//!
//! The §61 statutory push delivers a receipt-gated notice into the target's
//! personal inbox through the inbox crate's [`InboxDocSink`] (the concrete legal
//! delivery) and records the push row. Starting the engine AP- run is gated on
//! the annual-leave use promotion submittable definition (gap #1); until it exists the push is
//! recorded with `ap_run_id = NULL` and an honest `pending_engine_definition`
//! status — never a fabricated run.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use std::sync::Arc;

mod admission;
mod command_tx;
mod queue_visibility;
mod self_service;
#[path = "self_service_errors.rs"]
mod self_service_errors;
mod statutory_push;
mod statutory_push_notice;
use command_tx::map_leave_command_sqlx;

use console_inbox_application::InboxDocSink;
use console_kernel_core::{
    BranchScope, Date, ErrorKind, KernelError, LeaveRequestId, OrgId, UserId,
};
use console_leave_application::{
    CreateLeaveRequestCommand, ExactLeaveBalance, ImportEmployeeLeaveBalanceCommand,
    ImportEmployeeLeaveBalanceResult, LeaveBalancePage, LeaveBalanceView,
    LeaveChargeResolutionView, LeaveRequestPage, LeaveRequestView, ListLeaveRequestsQuery,
    ListSelfLeaveRequestsQuery, ProposeAlternateDatesCommand, ResolveLeaveChargeCommand,
    SelfLeaveBalanceView, SelfLeaveFilingState, micros_to_boundary_f64,
};
pub use console_leave_application::{LeaveChargeFuture, ResolveLeaveChargeQuery, WorkCalendarPort};
use console_leave_domain::{
    LeaveBalanceAmount, LeaveChargeAssessment, LeaveChargeResolutionOrigin,
    LeaveChargeReviewReason, LeaveChargeState, LeaveDateCharge, LeaveStatus, LeaveType, LeaveUnits,
    NewLeaveRequest, PartialDayPeriod, RecordedLeaveChargeSnapshot, SourceRevisionRef,
    TimeChangeGroundsCode, WorkObligation, alternate_leave_request, validate_alternate_dates,
};
use console_platform_db::{DbError, with_org_conn};
use console_platform_request_context::current_org;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, QueryBuilder, Row};

const REQUEST_COLUMNS: &str = "id, branch_id, requester_user_id, subject_employee_id, leave_type, \
     (COALESCE(charge_units, legacy_days) * 1000000)::bigint AS days_micros, \
     CASE WHEN charge_units IS NULL THEN NULL ELSE (charge_units * 1000000)::bigint END AS charge_micros, \
     charge_state, charge_review_reasons, request_version, charge_version, partial_day_period, \
     (SELECT server_digest FROM leave_charge_resolutions lcr \
       WHERE lcr.id = leave_requests.current_charge_resolution_id) AS charge_digest, \
     (SELECT resolved_by FROM leave_charge_resolutions lcr \
       WHERE lcr.id = leave_requests.current_charge_resolution_id) AS charge_resolved_by, \
     (SELECT resolution_origin FROM leave_charge_resolutions lcr \
       WHERE lcr.id = leave_requests.current_charge_resolution_id) AS charge_resolution_origin, \
     start_date, end_date, reason, status, decided_by, decided_at, decision_comment, \
     time_change_grounds, time_change_evidence, \
     alternate_start_date, alternate_end_date, alternate_partial_day_period, alternate_proposed_at, \
     ap_run_id, created_at";

#[derive(Debug, thiserror::Error)]
pub enum PgLeaveError {
    #[error(transparent)]
    Db(#[from] DbError),

    #[error(transparent)]
    Domain(#[from] KernelError),

    #[error("active employee has no explicit home branch")]
    MissingHomeBranch,

    #[error("leave request overlaps an existing pending or approved leave request")]
    OverlappingRequest,

    #[error("leave request covers a closed attendance or payroll period")]
    PeriodClosed,

    #[error("leave charge requires review before approval: {0:?}")]
    ChargeReviewRequired(Vec<LeaveChargeReviewReason>),

    #[error("leave request version changed concurrently")]
    ConcurrentModification,

    #[error("leave command database capability is unavailable")]
    CommandUnavailable,
}

impl PgLeaveError {
    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        self_service_errors::error_kind(self)
    }
}

impl From<sqlx::Error> for PgLeaveError {
    fn from(value: sqlx::Error) -> Self {
        Self::Db(DbError::from(value))
    }
}

impl From<PgLeaveError> for KernelError {
    fn from(value: PgLeaveError) -> Self {
        self_service_errors::into_kernel(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmployeeHomeBranchUpdate {
    pub employee_id: uuid::Uuid,
    pub home_branch_id: uuid::Uuid,
    pub updated_at: time::OffsetDateTime,
}

/// Validated input for the atomic People employee-create command.
#[derive(Debug)]
pub struct CreateEmployeeCommand {
    pub employee_id: uuid::Uuid,
    pub employee_number: String,
    pub name: String,
    pub company: String,
    pub employment_type: String,
    pub phone_e164: String,
    pub org_unit: String,
    pub position: String,
    pub site: String,
    pub home_branch_id: uuid::Uuid,
    pub base_pay: String,
    pub idempotency_key: String,
    pub request_hash: String,
    pub actor: UserId,
    pub trace: console_kernel_core::TraceContext,
}

/// Result of the atomic People employee-create command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmployeeCreateResult {
    pub employee_id: uuid::Uuid,
    pub replayed: bool,
}

#[derive(Clone)]
pub struct PgLeaveStore {
    pool: PgPool,
    leave_command_pool: Option<PgPool>,
    inbox: Arc<dyn InboxDocSink>,
    work_calendar: Arc<dyn WorkCalendarPort>,
}

#[derive(Debug, Default)]
pub struct ManualReferenceCalendar;

impl WorkCalendarPort for ManualReferenceCalendar {
    fn resolve_charge(
        &self,
        _query: ResolveLeaveChargeQuery,
    ) -> console_leave_application::LeaveChargeFuture<'_> {
        Box::pin(async {
            LeaveChargeAssessment::review_required(vec![
                LeaveChargeReviewReason::MissingCalendar,
                LeaveChargeReviewReason::MissingPolicy,
            ])
        })
    }
}

impl std::fmt::Debug for PgLeaveStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PgLeaveStore").finish_non_exhaustive()
    }
}

impl PgLeaveStore {
    #[must_use]
    pub fn new(pool: PgPool, inbox: Arc<dyn InboxDocSink>) -> Self {
        Self {
            pool,
            leave_command_pool: None,
            inbox,
            work_calendar: Arc::new(ManualReferenceCalendar),
        }
    }

    #[must_use]
    pub fn with_work_calendar(
        pool: PgPool,
        inbox: Arc<dyn InboxDocSink>,
        work_calendar: Arc<dyn WorkCalendarPort>,
    ) -> Self {
        Self {
            pool,
            leave_command_pool: None,
            inbox,
            work_calendar,
        }
    }

    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Bind the isolated EXECUTE-only `console_leave_cmd` pool used for all leave
    /// mutations. Read paths continue to use the ordinary `console_rt` pool.
    #[must_use]
    pub fn with_leave_command_pool(mut self, pool: PgPool) -> Self {
        self.leave_command_pool = Some(pool);
        self
    }

    /// Create one employee and its employment facts through the isolated
    /// command capability. The database owns idempotency, branch authority,
    /// lifecycle evidence, and audit in one transaction.
    pub async fn create_employee(
        &self,
        command: CreateEmployeeCommand,
    ) -> Result<EmployeeCreateResult, PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let row = self
            .command_row(
                sqlx::query(
                    "SELECT * FROM leave_api.create_employee(\
             $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12::numeric,$13,$14,$15,$16,$17)",
                )
                .bind(org.as_uuid())
                .bind(command.employee_id)
                .bind(command.employee_number)
                .bind(command.name)
                .bind(command.company)
                .bind(command.employment_type)
                .bind(command.phone_e164)
                .bind(command.org_unit)
                .bind(command.position)
                .bind(command.site)
                .bind(command.home_branch_id)
                .bind(command.base_pay)
                .bind(command.idempotency_key)
                .bind(command.request_hash)
                .bind(command.actor.as_uuid())
                .bind(command.trace.trace_id())
                .bind(command.trace.span_id()),
            )
            .await?;
        Ok(EmployeeCreateResult {
            employee_id: row.try_get("employee_id")?,
            replayed: row.try_get("replayed")?,
        })
    }

    /// Apply an imported exact balance snapshot through the database-owned,
    /// payload-bound idempotent command and return its CAS result.
    pub async fn import_employee_leave_balance(
        &self,
        command: ImportEmployeeLeaveBalanceCommand,
    ) -> Result<ImportEmployeeLeaveBalanceResult, PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let accrued = command.accrued.map(|value| value.canonical_decimal());
        let used = command.used.map(|value| value.canonical_decimal());
        let remaining = command.remaining.map(|value| value.canonical_decimal());
        let row = self
            .command_row(
                sqlx::query(
                    "SELECT * FROM leave_api.import_employee_leave_balance(\
             $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
                )
                .bind(org.as_uuid())
                .bind(command.employee_id)
                .bind(command.expected_updated_at)
                .bind(accrued.as_deref())
                .bind(used.as_deref())
                .bind(remaining.as_deref())
                .bind(&command.source_kind)
                .bind(&command.source_ref)
                .bind(&command.idempotency_key)
                .bind(command.actor.as_uuid())
                .bind(command.trace.trace_id())
                .bind(command.trace.span_id()),
            )
            .await?;
        Ok(ImportEmployeeLeaveBalanceResult {
            employee_id: row.try_get("employee_id")?,
            updated_at: row.try_get("updated_at")?,
            changed: row.try_get("changed")?,
            replayed: row.try_get("replayed")?,
        })
    }

    /// Atomically apply an employee roster import, its protected balance
    /// snapshots and receipts, and optional staged-run completion.
    pub async fn apply_employee_import_batch(
        &self,
        run_id: Option<uuid::Uuid>,
        source_ref: &str,
        rows: &serde_json::Value,
        actor: UserId,
        apply_audit: &serde_json::Value,
        trace: console_kernel_core::TraceContext,
    ) -> Result<serde_json::Value, PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let row = self
            .command_row(
                sqlx::query(
                    "SELECT * FROM leave_api.apply_employee_import_batch(\
             $1,$2,$3,$4,$5,$6,$7,$8)",
                )
                .bind(org.as_uuid())
                .bind(run_id)
                .bind(source_ref)
                .bind(rows)
                .bind(actor.as_uuid())
                .bind(apply_audit)
                .bind(trace.trace_id())
                .bind(trace.span_id()),
            )
            .await?;
        Ok(row.try_get("report")?)
    }

    // -----------------------------------------------------------------------
    // Create (crate-level write port — see application docs)
    // -----------------------------------------------------------------------

    /// Insert a pending leave request. Domain validation happens in the caller
    /// (`NewLeaveRequest`); the row is created `pending`, unassigned.
    pub async fn create_request(
        &self,
        command: CreateLeaveRequestCommand,
    ) -> Result<LeaveRequestView, PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let (subject_employee_id, branch_id) = self
            .resolve_self_filing_context(command.requester_user_id)
            .await?;
        if subject_employee_id != command.subject_employee_id {
            return Err(KernelError::forbidden(
                "self-service leave subject must be the caller's linked employee",
            )
            .into());
        }
        let id = LeaveRequestId::new();
        let request = command.request;
        let assessment = self
            .work_calendar
            .resolve_charge(ResolveLeaveChargeQuery {
                org_id: org,
                branch_id,
                subject_employee_id,
                leave_type: request.leave_type,
                start_date: request.start_date,
                end_date: request.end_date,
                partial_day_period: request.partial_day_period,
                as_of: command.occurred_at,
            })
            .await?;

        let (review_reasons, date_charges, calendar_ref, policy_ref, supporting_refs) =
            match assessment {
                LeaveChargeAssessment::ReviewRequired { reasons } => {
                    if reasons.is_empty() {
                        return Err(KernelError::internal(
                            "work-calendar adapter returned review-required without reasons",
                        )
                        .into());
                    }
                    (
                        reasons
                            .into_iter()
                            .map(|reason| reason.as_str().to_owned())
                            .collect(),
                        None,
                        None,
                        None,
                        None,
                    )
                }
                LeaveChargeAssessment::Resolved { evidence } => {
                    if evidence.home_branch_id != branch_id {
                        return Err(KernelError::conflict(
                            "work-calendar evidence does not match the pinned home branch",
                        )
                        .into());
                    }
                    // Preserve rich domain validation at the adapter edge. The
                    // database repeats the security-critical shape/total checks
                    // and derives the persisted total, version, and digest.
                    let snapshot = canonical_snapshot(
                        branch_id,
                        request.leave_type,
                        request.partial_day_period,
                        request.start_date,
                        request.end_date,
                        evidence.date_charges,
                        evidence.calendar_revision_ref,
                        evidence.policy_revision_ref,
                        evidence.supporting_source_refs,
                    )?;
                    (
                        Vec::new(),
                        Some(
                            serde_json::to_value(&snapshot.date_charges).map_err(|error| {
                                PgLeaveError::Domain(KernelError::internal(error.to_string()))
                            })?,
                        ),
                        Some(
                            serde_json::to_value(&snapshot.calendar_revision_ref).map_err(
                                |error| {
                                    PgLeaveError::Domain(KernelError::internal(error.to_string()))
                                },
                            )?,
                        ),
                        Some(serde_json::to_value(&snapshot.policy_revision_ref).map_err(
                            |error| PgLeaveError::Domain(KernelError::internal(error.to_string())),
                        )?),
                        Some(
                            serde_json::to_value(&snapshot.supporting_source_refs).map_err(
                                |error| {
                                    PgLeaveError::Domain(KernelError::internal(error.to_string()))
                                },
                            )?,
                        ),
                    )
                }
            };

        let created = self
            .command_row(
                sqlx::query(
                    "SELECT * FROM leave_api.create_request(\
             $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)",
                )
                .bind(org.as_uuid())
                .bind(id.as_uuid())
                .bind(command.requester_user_id.as_uuid())
                .bind(request.leave_type.as_str())
                .bind(request.start_date)
                .bind(request.end_date)
                .bind(request.partial_day_period.map(|period| period.as_str()))
                .bind(review_reasons)
                .bind(date_charges.as_ref().map(|_| branch_id))
                .bind(date_charges)
                .bind(calendar_ref)
                .bind(policy_ref)
                .bind(supporting_refs)
                .bind(command.idempotency_key)
                .bind(command.trace.trace_id())
                .bind(command.trace.span_id()),
            )
            .await?;
        let committed_id = LeaveRequestId::from_uuid(created.try_get("request_id")?);

        self.fetch_request(org, committed_id).await?.ok_or_else(|| {
            PgLeaveError::Domain(KernelError::internal(
                "leave command committed but created request was not readable",
            ))
        })
    }

    /// Resolve the caller's OWN filing context for a self-service leave request:
    /// the employee record linked to their account and the branch its approval
    /// routes to. Both come from the caller's trusted server-side identity, never
    /// from request input, so a caller can only ever file for their own employee.
    /// Fail-closed: routing uses only the active employee's explicit home branch;
    /// user-branch memberships are authorization scope, never routing authority.
    pub async fn resolve_self_filing_context(
        &self,
        user_id: UserId,
    ) -> Result<(uuid::Uuid, uuid::Uuid), PgLeaveError> {
        let (employee_id, branch_id) = self.resolve_self_employee_identity(user_id).await?;
        Ok((
            employee_id,
            branch_id.ok_or(PgLeaveError::MissingHomeBranch)?,
        ))
    }

    async fn resolve_self_employee_identity(
        &self,
        user_id: UserId,
    ) -> Result<(uuid::Uuid, Option<uuid::Uuid>), PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let uid = *user_id.as_uuid();
        let row = with_org_conn::<_, _, PgLeaveError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                Ok(sqlx::query(
                    "SELECT e.id AS employee_id, \
                            CASE WHEN b.deactivated_at IS NULL THEN e.home_branch_id ELSE NULL END AS branch_id \
                     FROM users u \
                     JOIN employees e ON e.id = u.employee_id AND e.org_id = u.org_id \
                     LEFT JOIN branches b ON b.id = e.home_branch_id AND b.org_id = e.org_id \
                     WHERE u.id = $1 AND u.employee_id IS NOT NULL \
                       AND u.is_active AND e.employment_status = 'ACTIVE'",
                )
                .bind(uid)
                .fetch_optional(tx.as_mut())
                .await?)
            })
        })
        .await?;
        let row = row.ok_or_else(|| {
            PgLeaveError::Domain(KernelError::forbidden(
                "no active linked employee for self-service leave",
            ))
        })?;
        Ok((row.try_get("employee_id")?, row.try_get("branch_id")?))
    }

    // -----------------------------------------------------------------------
    // Queue read (Cedar employee visibility)
    // -----------------------------------------------------------------------

    pub async fn list_requests(
        &self,
        query: ListLeaveRequestsQuery,
    ) -> Result<LeaveRequestPage, PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let limit = query.limit.clamp(1, 200);
        let rows = with_org_conn::<_, _, PgLeaveError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let visibility = queue_visibility::load(tx, org, query.reader).await?;
                let cursor = if let Some(cursor_id) = query.cursor {
                    let mut cursor_builder = QueryBuilder::<Postgres>::new(
                        "SELECT CASE WHEN status = 'pending' THEN 1 ELSE 0 END AS pending_rank, created_at, id FROM leave_requests WHERE id = ",
                    );
                    cursor_builder.push_bind(*cursor_id.as_uuid());
                    cursor_builder.push(" AND ");
                    visibility.push(&mut cursor_builder);
                    if let Some(status) = query.status {
                        cursor_builder.push(" AND status = ");
                        cursor_builder.push_bind(status.as_str());
                    }
                    let row = cursor_builder
                        .build()
                        .fetch_optional(tx.as_mut())
                        .await?
                        .ok_or_else(|| {
                            KernelError::not_found("leave request cursor was not found")
                        })?;
                    Some((
                        row.try_get::<i32, _>("pending_rank")?,
                        row.try_get::<time::OffsetDateTime, _>("created_at")?,
                        row.try_get::<uuid::Uuid, _>("id")?,
                    ))
                } else {
                    None
                };

                // Released clients know no withdrawn status, and a withdrawn request asks nothing.
                let mut builder = QueryBuilder::<Postgres>::new(format!(
                    "SELECT {REQUEST_COLUMNS} FROM leave_requests WHERE status <> 'withdrawn' AND "
                ));
                visibility.push(&mut builder);
                if let Some(status) = query.status {
                    builder.push(" AND status = ");
                    builder.push_bind(status.as_str());
                }
                if let Some((pending_rank, created_at, id)) = cursor {
                    builder.push(
                        " AND (CASE WHEN status = 'pending' THEN 1 ELSE 0 END, created_at, id) < (",
                    );
                    builder.push_bind(pending_rank);
                    builder.push(", ");
                    builder.push_bind(created_at);
                    builder.push(", ");
                    builder.push_bind(id);
                    builder.push(")");
                }
                // Pending first (the actionable queue), then newest. Fetch one
                // look-ahead row so the response never silently truncates.
                builder.push(
                    " ORDER BY CASE WHEN status = 'pending' THEN 1 ELSE 0 END DESC, created_at DESC, id DESC LIMIT ",
                );
                builder.push_bind(limit + 1);
                Ok(builder.build().fetch_all(tx.as_mut()).await?)
            })
        })
        .await?;
        let mut items = rows
            .iter()
            .map(request_from_row)
            .collect::<Result<Vec<_>, _>>()?;
        let next_cursor = if i64::try_from(items.len()).unwrap_or(0) > limit {
            items.truncate(usize::try_from(limit).unwrap_or(items.len()));
            items.last().map(|request| request.id)
        } else {
            None
        };
        Ok(LeaveRequestPage { items, next_cursor })
    }

    /// Return only the authenticated requester's own leave history. Both the
    /// requester and subject employee predicates are required so a stale or
    /// corrupted user link cannot broaden this read.
    pub async fn list_self_requests(
        &self,
        query: ListSelfLeaveRequestsQuery,
    ) -> Result<LeaveRequestPage, PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let (employee_id, _) = self.resolve_self_employee_identity(query.requester).await?;
        let requester = *query.requester.as_uuid();
        let limit = query.limit.clamp(1, 200);
        let rows = with_org_conn::<_, _, PgLeaveError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let cursor = if let Some(cursor_id) = query.cursor {
                    let row = sqlx::query(
                        "SELECT created_at, id FROM leave_requests \
                         WHERE id = $1 AND requester_user_id = $2 AND subject_employee_id = $3",
                    )
                    .bind(*cursor_id.as_uuid())
                    .bind(requester)
                    .bind(employee_id)
                    .fetch_optional(tx.as_mut())
                    .await?
                    .ok_or_else(|| KernelError::not_found("leave request cursor was not found"))?;
                    Some((
                        row.try_get::<time::OffsetDateTime, _>("created_at")?,
                        row.try_get::<uuid::Uuid, _>("id")?,
                    ))
                } else {
                    None
                };

                let mut builder = QueryBuilder::<Postgres>::new(format!(
                    "SELECT {REQUEST_COLUMNS} FROM leave_requests \
                     WHERE status <> 'withdrawn' AND requester_user_id = "
                ));
                builder.push_bind(requester);
                builder.push(" AND subject_employee_id = ");
                builder.push_bind(employee_id);
                if let Some((created_at, id)) = cursor {
                    builder.push(" AND (created_at, id) < (");
                    builder.push_bind(created_at);
                    builder.push(", ");
                    builder.push_bind(id);
                    builder.push(")");
                }
                builder.push(" ORDER BY created_at DESC, id DESC LIMIT ");
                builder.push_bind(limit + 1);
                Ok(builder.build().fetch_all(tx.as_mut()).await?)
            })
        })
        .await?;
        let mut items = rows
            .iter()
            .map(request_from_row)
            .collect::<Result<Vec<_>, _>>()?;
        let next_cursor = if i64::try_from(items.len()).unwrap_or(0) > limit {
            items.truncate(usize::try_from(limit).unwrap_or(items.len()));
            items.last().map(|request| request.id)
        } else {
            None
        };
        Ok(LeaveRequestPage { items, next_cursor })
    }

    pub async fn get_self_balance(
        &self,
        requester: UserId,
    ) -> Result<SelfLeaveBalanceView, PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let (employee_id, home_branch_id) = self.resolve_self_employee_identity(requester).await?;
        let row = with_org_conn::<_, _, PgLeaveError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                Ok(sqlx::query(
                    "SELECT id, name, \
                     (leave_accrued * 1000000)::bigint AS accrued_micros, \
                     (leave_used * 1000000)::bigint AS used_micros, \
                     (leave_remaining * 1000000)::bigint AS remaining_micros \
                     FROM employees WHERE id = $1",
                )
                .bind(employee_id)
                .fetch_one(tx.as_mut())
                .await?)
            })
        })
        .await?;
        let org_unit = self.resolve_self_org_unit(org, employee_id).await?;
        Ok(SelfLeaveBalanceView {
            employee_id: row.try_get("id")?,
            name: row.try_get("name")?,
            org_unit,
            accrued_units: optional_units(&row, "accrued_micros")?,
            used_units: optional_units(&row, "used_micros")?,
            remaining_units: optional_units(&row, "remaining_micros")?,
            filing_state: if home_branch_id.is_some() {
                SelfLeaveFilingState::Ready
            } else {
                SelfLeaveFilingState::HomeBranchRequired
            },
            home_branch_id,
        })
    }

    // -----------------------------------------------------------------------
    // Resolve exact charge / decide
    // -----------------------------------------------------------------------

    pub async fn resolve_charge(
        &self,
        command: ResolveLeaveChargeCommand,
    ) -> Result<LeaveChargeResolutionView, PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let existing = self
            .fetch_managed_request(org, command.request_id, command.resolver)
            .await?;
        if existing.status != LeaveStatus::Pending {
            return Err(KernelError::conflict(
                "only a pending leave request can receive a charge resolution",
            )
            .into());
        }
        if existing.requester_user_id == command.resolver {
            return Err(
                KernelError::forbidden("requester cannot resolve their own leave charge").into(),
            );
        }
        if existing.request_version != command.expected_version {
            return Err(PgLeaveError::ConcurrentModification);
        }

        let snapshot = canonical_snapshot(
            existing.branch_id,
            existing.leave_type,
            existing.partial_day_period,
            existing.start_date,
            existing.end_date,
            command.date_charges,
            command.calendar_revision_ref,
            command.policy_revision_ref,
            command.supporting_source_refs,
        )?;
        let date_charges = serde_json::to_value(&snapshot.date_charges)
            .map_err(|error| KernelError::internal(error.to_string()))?;
        let calendar_ref = serde_json::to_value(&snapshot.calendar_revision_ref)
            .map_err(|error| KernelError::internal(error.to_string()))?;
        let policy_ref = serde_json::to_value(&snapshot.policy_revision_ref)
            .map_err(|error| KernelError::internal(error.to_string()))?;
        let supporting_refs = serde_json::to_value(&snapshot.supporting_source_refs)
            .map_err(|error| KernelError::internal(error.to_string()))?;
        let row = self
            .command_row(
                sqlx::query(
                    "SELECT * FROM leave_api.resolve_charge(\
             $1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
                )
                .bind(org.as_uuid())
                .bind(command.request_id.as_uuid())
                .bind(command.resolver.as_uuid())
                .bind(command.expected_version)
                .bind(date_charges)
                .bind(calendar_ref)
                .bind(policy_ref)
                .bind(supporting_refs)
                .bind(command.trace.trace_id())
                .bind(command.trace.span_id()),
            )
            .await?;
        let charge_micros: i64 = row.try_get("charge_micros")?;
        Ok(LeaveChargeResolutionView {
            request_id: command.request_id,
            request_version: row.try_get("request_version")?,
            charge_units: LeaveUnits::from_micros(charge_micros)?,
            charge_state: LeaveChargeState::Resolved,
            charge_version: row.try_get("charge_version")?,
            server_digest: row.try_get("server_digest")?,
            resolution_origin: LeaveChargeResolutionOrigin::Manual,
            resolved_by: Some(command.resolver),
        })
    }

    /// Worker-only alternate leave timing on a `time_change_consult` row (§60⑤).
    pub async fn propose_alternate_dates(
        &self,
        command: ProposeAlternateDatesCommand,
    ) -> Result<LeaveRequestView, PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let existing = self
            .fetch_request_for_requester(org, command.request_id, command.proposer)
            .await?
            .ok_or_else(|| KernelError::not_found("leave request not found"))?;
        if existing.status != LeaveStatus::TimeChangeConsult {
            return Err(KernelError::conflict(
                "alternate dates may only be proposed on a time_change_consult request",
            )
            .into());
        }
        if existing.requester_user_id != command.proposer {
            return Err(KernelError::forbidden(
                "alternate dates may only be proposed by the original requester",
            )
            .into());
        }
        let original = NewLeaveRequest::new(
            existing.leave_type,
            existing.start_date,
            existing.end_date,
            existing.partial_day_period,
        )?;
        let proposed = alternate_leave_request(
            existing.leave_type,
            command.start_date,
            command.end_date,
            existing.partial_day_period,
        )?;
        validate_alternate_dates(&original, proposed)?;

        let row = self
            .command_row(
                sqlx::query(
                    "SELECT * FROM leave_api.propose_alternate_dates(\
             $1,$2,$3,$4,$5,$6,$7)",
                )
                .bind(org.as_uuid())
                .bind(command.request_id.as_uuid())
                .bind(command.proposer.as_uuid())
                .bind(command.start_date)
                .bind(command.end_date)
                .bind(command.trace.trace_id())
                .bind(command.trace.span_id()),
            )
            .await?;
        let request_id = LeaveRequestId::from_uuid(row.try_get("request_id")?);
        self.fetch_request_for_requester(org, request_id, command.proposer)
            .await?
            .ok_or_else(|| {
                PgLeaveError::Domain(KernelError::internal(
                    "leave command committed but consult request was not readable",
                ))
            })
    }

    async fn fetch_request_for_requester(
        &self,
        org: OrgId,
        id: LeaveRequestId,
        requester: UserId,
    ) -> Result<Option<LeaveRequestView>, PgLeaveError> {
        let id_uuid = *id.as_uuid();
        let requester_uuid = *requester.as_uuid();
        let row = with_org_conn::<_, _, PgLeaveError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let mut builder = QueryBuilder::<Postgres>::new(format!(
                    "SELECT {REQUEST_COLUMNS} FROM leave_requests WHERE id = "
                ));
                builder.push_bind(id_uuid);
                builder.push(" AND requester_user_id = ");
                builder.push_bind(requester_uuid);
                Ok(builder.build().fetch_optional(tx.as_mut()).await?)
            })
        })
        .await?;
        row.as_ref().map(request_from_row).transpose()
    }

    async fn fetch_request(
        &self,
        org: OrgId,
        id: LeaveRequestId,
    ) -> Result<Option<LeaveRequestView>, PgLeaveError> {
        let row = with_org_conn::<_, _, PgLeaveError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let mut builder = QueryBuilder::<Postgres>::new(format!(
                    "SELECT {REQUEST_COLUMNS} FROM leave_requests WHERE id = "
                ));
                builder.push_bind(*id.as_uuid());
                Ok(builder.build().fetch_optional(tx.as_mut()).await?)
            })
        })
        .await?;
        row.as_ref().map(request_from_row).transpose()
    }

    async fn fetch_decidable_request(
        &self,
        org: OrgId,
        id: LeaveRequestId,
        actor: UserId,
    ) -> Result<LeaveRequestView, PgLeaveError> {
        let request = self.fetch_request(org, id).await?.ok_or_else(|| {
            KernelError::forbidden(
                "leave management is not permitted at this employee or routing scope",
            )
        })?;
        self.require_decision(actor, request.subject_employee_id, Some(request.branch_id))
            .await?;
        Ok(request)
    }

    async fn fetch_managed_request(
        &self,
        org: OrgId,
        id: LeaveRequestId,
        actor: UserId,
    ) -> Result<LeaveRequestView, PgLeaveError> {
        let request = self.fetch_request(org, id).await?.ok_or_else(|| {
            KernelError::forbidden(
                "leave management is not permitted at this employee or routing scope",
            )
        })?;
        self.require_management(
            actor,
            request.subject_employee_id,
            Some(request.branch_id),
            None,
        )
        .await?;
        Ok(request)
    }

    // -----------------------------------------------------------------------
    // Balances roster (reads the existing employees leave ledger; no duplicate)
    // -----------------------------------------------------------------------

    pub async fn list_balances(
        &self,
        branch_scope: BranchScope,
    ) -> Result<LeaveBalancePage, PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let rows = with_org_conn::<_, _, PgLeaveError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let mut builder = QueryBuilder::<Postgres>::new(
                    "SELECT pe.id, pe.name, pe.org_unit, \
                            (COALESCE(pe.leave_accrued, 0) * 1000000)::bigint AS grant_micros, \
                            (COALESCE(pe.leave_used, 0) * 1000000)::bigint AS used_micros, \
                            (COALESCE(pe.leave_remaining, 0) * 1000000)::bigint AS left_micros, \
                            linked.user_id AS target_user_id, \
                            COALESCE(linked.branch_id, pe.home_branch_id) AS branch_id \
                     FROM person_employees_current pe \
                     LEFT JOIN LATERAL ( \
                         SELECT u.id AS user_id, \
                                COALESCE( \
                                    (SELECT ub.branch_id FROM user_branches ub \
                                      WHERE ub.user_id = u.id AND ub.org_id = u.org_id \
                                        AND ub.branch_id = pe.home_branch_id LIMIT 1), \
                                    (SELECT ub.branch_id FROM user_branches ub \
                                      WHERE ub.user_id = u.id AND ub.org_id = u.org_id \
                                      ORDER BY ub.branch_id ASC LIMIT 1) \
                                ) AS branch_id \
                           FROM users u \
                          WHERE u.employee_id = pe.id AND u.org_id = pe.org_id AND u.is_active \
                          ORDER BY u.created_at ASC, u.id ASC LIMIT 1 \
                     ) linked ON TRUE \
                     WHERE (pe.leave_accrued IS NOT NULL \
                        OR pe.leave_used IS NOT NULL OR pe.leave_remaining IS NOT NULL) AND ",
                );
                push_employee_branch_scope(&mut builder, &branch_scope);
                builder.push(" ORDER BY pe.name ASC, pe.id ASC");
                Ok(builder.build().fetch_all(tx.as_mut()).await?)
            })
        })
        .await?;
        let items = rows
            .iter()
            .map(balance_from_row)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(LeaveBalancePage { items })
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn push_employee_branch_scope(builder: &mut QueryBuilder<Postgres>, scope: &BranchScope) {
    match scope {
        BranchScope::All => {
            builder.push("TRUE");
        }
        BranchScope::Branches(branches) if branches.is_empty() => {
            builder.push("FALSE");
        }
        BranchScope::Branches(branches) => {
            let ids = branches
                .iter()
                .map(|branch| *branch.as_uuid())
                .collect::<Vec<_>>();
            builder.push("pe.home_branch_id = ANY(");
            builder.push_bind(ids);
            builder.push(")");
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn canonical_snapshot(
    home_branch_id: uuid::Uuid,
    leave_type: LeaveType,
    partial_day_period: Option<PartialDayPeriod>,
    start_date: Date,
    end_date: Date,
    mut date_charges: Vec<LeaveDateCharge>,
    calendar_revision_ref: SourceRevisionRef,
    policy_revision_ref: SourceRevisionRef,
    supporting_source_refs: Vec<SourceRevisionRef>,
) -> Result<RecordedLeaveChargeSnapshot, PgLeaveError> {
    date_charges.sort_by_key(|charge| charge.date);
    let mut expected_date = start_date;
    let mut total = LeaveUnits::ZERO;
    for charge in &date_charges {
        if charge.date != expected_date {
            return Err(KernelError::validation(
                "charge evidence must contain every requested date exactly once",
            )
            .into());
        }
        match &charge.obligation {
            WorkObligation::Scheduled { minutes } if *minutes == 0 => {
                return Err(KernelError::validation(
                    "scheduled work obligation must contain positive minutes",
                )
                .into());
            }
            WorkObligation::Scheduled { .. } if charge.units == LeaveUnits::ZERO => {
                return Err(KernelError::validation(
                    "scheduled work obligation must carry an exact positive charge",
                )
                .into());
            }
            WorkObligation::Scheduled { .. } if charge.units > LeaveUnits::ONE_DAY => {
                return Err(KernelError::validation(
                    "a scheduled date cannot charge more than one leave day",
                )
                .into());
            }
            WorkObligation::NotScheduled { .. } if charge.units != LeaveUnits::ZERO => {
                return Err(KernelError::validation(
                    "a non-scheduled date must carry zero leave units",
                )
                .into());
            }
            WorkObligation::Scheduled { .. } | WorkObligation::NotScheduled { .. } => {}
        }
        total = total.checked_add(charge.units)?;
        expected_date = expected_date.next_day().ok_or_else(|| {
            KernelError::validation("leave date range exceeds the supported calendar")
        })?;
    }
    if date_charges.is_empty() || expected_date.previous_day() != Some(end_date) {
        return Err(KernelError::validation(
            "charge evidence must cover the complete requested date range",
        )
        .into());
    }
    match leave_type {
        LeaveType::Annual => {
            if partial_day_period.is_some()
                || date_charges.iter().any(|charge| {
                    matches!(charge.obligation, WorkObligation::Scheduled { .. })
                        && charge.units != LeaveUnits::ONE_DAY
                })
            {
                return Err(KernelError::validation(
                    "annual leave must charge each scheduled date exactly one day",
                )
                .into());
            }
        }
        LeaveType::HalfDay => {
            let scheduled = date_charges
                .iter()
                .filter(|charge| matches!(charge.obligation, WorkObligation::Scheduled { .. }))
                .collect::<Vec<_>>();
            if partial_day_period.is_none()
                || start_date != end_date
                || scheduled.len() != 1
                || scheduled[0].units == LeaveUnits::ZERO
                || scheduled[0].units >= LeaveUnits::ONE_DAY
            {
                return Err(KernelError::validation(
                    "half-day leave requires one policy-pinned scheduled date with an exact fraction below one day",
                )
                .into());
            }
        }
    }
    if total == LeaveUnits::ZERO {
        return Err(KernelError::validation(
            "resolved leave charge must total more than zero units",
        )
        .into());
    }
    if total > LeaveUnits::from_micros(366_000_000)? {
        return Err(
            KernelError::validation("resolved leave charge must not exceed 366 days").into(),
        );
    }
    let canonical = serde_json::to_vec(&(
        home_branch_id,
        leave_type,
        partial_day_period,
        &calendar_revision_ref,
        &policy_revision_ref,
        &supporting_source_refs,
        &date_charges,
        total.micros(),
    ))
    .map_err(|error| KernelError::internal(error.to_string()))?;
    let server_digest = hex::encode(Sha256::digest(canonical));
    Ok(RecordedLeaveChargeSnapshot {
        home_branch_id,
        leave_type,
        partial_day_period,
        calendar_revision_ref,
        policy_revision_ref,
        supporting_source_refs,
        date_charges,
        total_units: total,
        server_digest,
    })
}

fn request_from_row(row: &sqlx::postgres::PgRow) -> Result<LeaveRequestView, PgLeaveError> {
    let decided_by: Option<uuid::Uuid> = row.try_get("decided_by")?;
    let charge_resolved_by: Option<uuid::Uuid> = row.try_get("charge_resolved_by")?;
    let charge_resolution_origin: Option<String> = row.try_get("charge_resolution_origin")?;
    let ap_run_id: Option<uuid::Uuid> = row.try_get("ap_run_id")?;
    let days_micros: i64 = row.try_get("days_micros")?;
    let days_exact = LeaveBalanceAmount::from_micros(days_micros)?;
    let charge_micros: Option<i64> = row.try_get("charge_micros")?;
    let review_reasons: Vec<String> = row.try_get("charge_review_reasons")?;
    Ok(LeaveRequestView {
        id: LeaveRequestId::from_uuid(row.try_get("id")?),
        branch_id: row.try_get("branch_id")?,
        requester_user_id: UserId::from_uuid(row.try_get("requester_user_id")?),
        subject_employee_id: row.try_get("subject_employee_id")?,
        leave_type: LeaveType::parse(row.try_get::<String, _>("leave_type")?.as_str())?,
        days: micros_to_boundary_f64(days_exact.micros()),
        charge_units: charge_micros.map(LeaveUnits::from_micros).transpose()?,
        charge_state: LeaveChargeState::parse(row.try_get::<String, _>("charge_state")?.as_str())?,
        charge_review_reasons: review_reasons
            .iter()
            .map(|reason| LeaveChargeReviewReason::parse(reason))
            .collect::<Result<Vec<_>, _>>()?,
        request_version: row.try_get("request_version")?,
        charge_version: row.try_get("charge_version")?,
        charge_digest: row.try_get::<Option<String>, _>("charge_digest")?,
        charge_resolved_by: charge_resolved_by.map(UserId::from_uuid),
        charge_resolution_origin: charge_resolution_origin
            .as_deref()
            .map(LeaveChargeResolutionOrigin::parse)
            .transpose()?,
        partial_day_period: row
            .try_get::<Option<String>, _>("partial_day_period")?
            .map(|period| console_leave_domain::PartialDayPeriod::parse(&period))
            .transpose()?,
        start_date: row.try_get::<Date, _>("start_date")?,
        end_date: row.try_get::<Date, _>("end_date")?,
        reason: row.try_get("reason")?,
        status: LeaveStatus::parse(row.try_get::<String, _>("status")?.as_str())?,
        decided_by: decided_by.map(UserId::from_uuid),
        decided_at: row.try_get("decided_at")?,
        decision_comment: row.try_get("decision_comment")?,
        time_change_grounds: row
            .try_get::<Option<String>, _>("time_change_grounds")?
            .map(|code| TimeChangeGroundsCode::parse(&code))
            .transpose()?,
        time_change_evidence: row.try_get("time_change_evidence")?,
        alternate_start_date: row.try_get("alternate_start_date")?,
        alternate_end_date: row.try_get("alternate_end_date")?,
        alternate_partial_day_period: row
            .try_get::<Option<String>, _>("alternate_partial_day_period")?
            .map(|period| PartialDayPeriod::parse(&period))
            .transpose()?,
        alternate_proposed_at: row.try_get("alternate_proposed_at")?,
        ap_run_id,
        created_at: row.try_get("created_at")?,
    })
}

fn optional_units(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<LeaveBalanceAmount>, PgLeaveError> {
    row.try_get::<Option<i64>, _>(column)?
        .map(LeaveBalanceAmount::from_micros)
        .transpose()
        .map_err(PgLeaveError::Domain)
}

fn balance_from_row(row: &sqlx::postgres::PgRow) -> Result<LeaveBalanceView, PgLeaveError> {
    let exact = ExactLeaveBalance::from_micros(
        row.try_get("grant_micros")?,
        row.try_get("used_micros")?,
        row.try_get("left_micros")?,
    )?;
    Ok(exact.to_view(
        row.try_get("id")?,
        row.try_get("name")?,
        row.try_get("org_unit")?,
        row.try_get("target_user_id")?,
        row.try_get("branch_id")?,
    ))
}

#[cfg(test)]
mod exact_charge_tests {
    use super::*;
    use time::Month;

    fn test_date() -> Date {
        Date::from_calendar_date(2026, Month::July, 6).unwrap()
    }

    fn half_day_snapshot(micros: i64, policy_revision: &str) -> RecordedLeaveChargeSnapshot {
        canonical_snapshot(
            uuid::Uuid::new_v4(),
            LeaveType::HalfDay,
            Some(PartialDayPeriod::Am),
            test_date(),
            test_date(),
            vec![LeaveDateCharge {
                date: test_date(),
                obligation: WorkObligation::Scheduled { minutes: 480 },
                units: LeaveUnits::from_micros(micros).unwrap(),
            }],
            SourceRevisionRef::new("calendar", "kr-branch-calendar", "2026.7").unwrap(),
            SourceRevisionRef::new("policy", "collective-agreement", policy_revision).unwrap(),
            Vec::new(),
        )
        .unwrap()
    }

    #[test]
    fn policy_pinned_half_day_fractions_are_not_guessed() {
        for (micros, revision) in [(400_000, "four-tenths"), (500_000, "half")] {
            let snapshot = half_day_snapshot(micros, revision);
            assert_eq!(snapshot.total_units.micros(), micros);
            assert_eq!(snapshot.policy_revision_ref.revision(), revision);
        }
        assert_ne!(
            half_day_snapshot(400_000, "policy-a").server_digest,
            half_day_snapshot(400_000, "other-policy").server_digest
        );
    }

    #[test]
    fn one_date_can_never_charge_hundreds_of_days() {
        let error = canonical_snapshot(
            uuid::Uuid::new_v4(),
            LeaveType::Annual,
            None,
            test_date(),
            test_date(),
            vec![LeaveDateCharge {
                date: test_date(),
                obligation: WorkObligation::Scheduled { minutes: 480 },
                units: LeaveUnits::from_micros(366_000_000).unwrap(),
            }],
            SourceRevisionRef::new("calendar", "kr-branch-calendar", "2026.7").unwrap(),
            SourceRevisionRef::new("policy", "annual-leave", "v1").unwrap(),
            Vec::new(),
        )
        .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Validation);
    }
}

pub mod decisions;
