//! Payroll run lifecycle endpoints (CAP-PAYROLL-CONSOLE):
//! close-attendance → calculate → exception review → SoD approval →
//! operator-attested disbursement → release-gated payslip issuance.
//!
//! Authorization: Cedar pay:view admits reads; pay:edit admits commands. A run
//! of a pay group also needs that group's access, sensitive clearance included;
//! a run the caller may not read answers 404, as a run that does not exist.
//! Canonical facts and the data operation share the tenant transaction.
//!
//! Every mutation runs inside `with_audits` (mutation + audit event atomic);
//! admin reads of run-scoped data are themselves audited the same way. The
//! close preflight is audited too, but computes its verdict in a transaction
//! that persists nothing, so the verdict itself can never be persisted and
//! later trusted (TOCTOU); the close recomputes it in the closing transaction. A 404
//! never distinguishes "does not exist" from "another org's run" (RLS,
//! deny-by-omission). Lifecycle guards make every mutation replay-safe: a
//! second identical POST hits a state guard and returns a typed 409 instead
//! of double-applying (state-machine idempotency; there is no client
//! idempotency key to desynchronize).

#[path = "lifecycle_refusal.rs"]
mod lifecycle_refusal;
#[path = "payslip_payload.rs"]
mod payslip_payload;

use crate::lifecycle_step_up::{
    DecisionBody, parse_optional_issue_body, require_run_and_optional_step_up,
};
use crate::run_detail::run_detail_in_tx;
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use console_inbox_adapter_postgres::emit_inbox_doc_in_tx;
use console_inbox_application::EmitInboxDocCommand;
use console_inbox_domain::{InboxDocKind, NewInboxDoc};
use console_kernel_core::{AuditAction, AuditEvent, TraceContext, UserId};
use console_payroll_adapter_postgres::PayrollRunDetail;
use console_payroll_adapter_postgres::lifecycle::{
    self, ClosePreflight, ExceptionPage, PayrollException, PayslipDeliverySummary,
};
use console_platform_authz::Feature;
use console_platform_db::{with_audit, with_audits, with_org_conn};
use serde::Deserialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::access::require_run_in_tx;
use crate::{PageParams, PayrollRestState, RestError, principal_from_headers};

pub(crate) fn audit_event(
    actor: UserId,
    org: console_kernel_core::OrgId,
    action: &str,
    target_type: &'static str,
    target_id: impl ToString,
    after: Option<Value>,
) -> Result<AuditEvent, RestError> {
    Ok(AuditEvent::new(
        Some(actor),
        AuditAction::new(action).map_err(RestError::from_kernel)?,
        target_type,
        target_id.to_string(),
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_org(org)
    .with_snapshots(None, after))
}

// ---------------------------------------------------------------------------
// Close preflight + close
// ---------------------------------------------------------------------------

pub(crate) async fn get_close_preflight(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    // The verdict is computed in a transaction that persists nothing (the roster
    // it judges is rolled back), so no path here can persist it — and
    // `close_attendance_in_tx` therefore has no stored verdict to trust instead
    // of recomputing (TOCTOU). The read is still audited, in
    // its own transaction below, before the blocking refs are disclosed.
    let preflight = with_org_conn::<_, Option<ClosePreflight>, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunRead, run_id).await?;
            lifecycle::close_preflight_in_tx(tx, run_id)
                .await
                .map_err(RestError::from_lifecycle)
        })
    })
    .await?;
    let preflight = preflight
        .ok_or_else(|| RestError::new(StatusCode::NOT_FOUND, "not_found", "run not found"))?;
    let read_event = audit_event(
        actor,
        org,
        "payroll_run.preflight_read",
        "payroll_draft_run",
        run_id,
        // No `after_snap`: this row records THAT the run was read, never the
        // verdict. A verdict in the audit log is a readable cache, and
        // `close_attendance_in_tx` must recompute rather than trust one.
        None,
    )?;
    with_audit::<_, (), RestError>(&pool, read_event, |_tx| Box::pin(async { Ok(()) })).await?;
    Ok(Json(preflight).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CloseAttendanceBody {
    attest: bool,
}

pub(crate) async fn close_attendance(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Json(body): Json<CloseAttendanceBody>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let detail = with_audits::<_, PayrollRunDetail, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            if !body.attest {
                return Err(RestError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "validation",
                    "attest: true is required to close attendance",
                ));
            }

            let receipt = lifecycle::close_attendance_in_tx(
                tx,
                run_id,
                *actor.as_uuid(),
                OffsetDateTime::now_utc(),
            )
            .await
            .map_err(RestError::from_lifecycle)?;
            let detail = run_detail_in_tx(tx, run_id).await?;
            let event = audit_event(
                actor,
                org,
                "payroll_run.close",
                "payroll_draft_run",
                run_id,
                Some(receipt),
            )?;
            Ok((detail, vec![event]))
        })
    })
    .await?;
    Ok(Json(detail).into_response())
}

// ---------------------------------------------------------------------------
// Exceptions
// ---------------------------------------------------------------------------

pub(crate) async fn list_exceptions(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let page = with_audits::<_, Option<ExceptionPage>, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunRead, run_id).await?;
            let page = lifecycle::list_exceptions_in_tx(tx, run_id, params.limit, params.offset)
                .await
                .map_err(RestError::from_lifecycle)?;
            let events = if page.is_some() {
                vec![audit_event(
                    actor,
                    org,
                    "payroll_run.exceptions_read",
                    "payroll_draft_run",
                    run_id,
                    None,
                )?]
            } else {
                Vec::new()
            };
            Ok((page, events))
        })
    })
    .await?;
    let page =
        page.ok_or_else(|| RestError::new(StatusCode::NOT_FOUND, "not_found", "run not found"))?;
    Ok(Json(page).into_response())
}

#[derive(Debug, Deserialize)]
pub(crate) struct ResolveExceptionBody {
    action: String,
    reason: Option<String>,
}

pub(crate) async fn resolve_exception(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path((run_id, exception_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<ResolveExceptionBody>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let exception = with_audits::<_, PayrollException, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            let exception = lifecycle::resolve_exception_in_tx(
                tx,
                run_id,
                exception_id,
                *actor.as_uuid(),
                &body.action,
                body.reason.as_deref(),
            )
            .await
            .map_err(RestError::from_lifecycle)?;
            let event = audit_event(
                actor,
                org,
                "payroll_run.exception_resolve",
                "payroll_run_exception",
                exception_id,
                Some(json!({
                    "run_id": run_id,
                    "action": body.action,
                    "reason": body.reason,
                    "status": exception.status,
                })),
            )?;
            Ok((exception, vec![event]))
        })
    })
    .await?;
    Ok(Json(exception).into_response())
}

// ---------------------------------------------------------------------------
// Submission / decision / withdrawal
// ---------------------------------------------------------------------------

pub(crate) async fn submit_run(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let detail = with_audits::<_, PayrollRunDetail, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            lifecycle::submit_run_in_tx(tx, run_id, *actor.as_uuid())
                .await
                .map_err(RestError::from_lifecycle)?;
            let detail = run_detail_in_tx(tx, run_id).await?;
            let event = audit_event(
                actor,
                org,
                "payroll_run.submit",
                "payroll_draft_run",
                run_id,
                None,
            )?;
            Ok((detail, vec![event]))
        })
    })
    .await?;
    Ok(Json(detail).into_response())
}

pub(crate) async fn decide_run(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Json(body): Json<DecisionBody>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    // A return goes through the approvals inbox, where its release, reason catalog and offer apply.
    if !["APPROVE", "REJECT"]
        .iter()
        .any(|d| body.decision.trim().eq_ignore_ascii_case(d))
    {
        return Err(RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation",
            "decision: APPROVE or REJECT; return a run through the approvals inbox",
        ));
    }
    let step_up_verified = if body.decision.trim().eq_ignore_ascii_case("APPROVE") {
        require_run_and_optional_step_up(
            &state,
            &principal,
            run_id,
            body.step_up,
            "payroll run approval",
        )
        .await?
    } else {
        false
    };
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let detail = with_audits::<_, PayrollRunDetail, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            let input = console_payroll_adapter_postgres::approval_steps::PayrollStepDecisionInput {
                run_id,
                actor: *actor.as_uuid(),
                decision: &body.decision,
                reason_code: None,
                comment: body.reason.as_deref(),
                expected_step_id: body.expected_step_id,
                expected_version: body.expected_version.as_deref(),
                verify: Some(crate::OVERTIME_CHECKS),
                step_up_verified,
            };
            let outcome = console_payroll_adapter_postgres::approval_steps::decide_payroll_approval_step_in_tx(tx, input)
                .await
                .map_err(RestError::from_lifecycle)?;
            let detail = run_detail_in_tx(tx, run_id).await?;
            let event = audit_event(
                actor,
                org,
                "payroll_run.decide",
                "payroll_draft_run",
                run_id,
                Some(json!({
                    "decision": outcome.decision, "step_id": outcome.step_id,
                    "run_status": outcome.run_status, "reason": body.reason,
                    "acted_as_delegate_for": outcome.acted_as_delegate_for,
                })),
            )?;
            Ok((detail, vec![event]))
        })
    })
    .await?;
    Ok(Json(detail).into_response())
}

pub(crate) async fn withdraw_run(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let detail = with_audits::<_, PayrollRunDetail, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            lifecycle::withdraw_run_in_tx(tx, run_id)
                .await
                .map_err(RestError::from_lifecycle)?;
            let detail = run_detail_in_tx(tx, run_id).await?;
            let event = audit_event(
                actor,
                org,
                "payroll_run.withdraw",
                "payroll_draft_run",
                run_id,
                None,
            )?;
            Ok((detail, vec![event]))
        })
    })
    .await?;
    Ok(Json(detail).into_response())
}

// ---------------------------------------------------------------------------
// Payslip issuance + delivery readback
// ---------------------------------------------------------------------------

pub(crate) async fn issue_payslips(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    bytes: Bytes,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let step_up = parse_optional_issue_body(&bytes)?;
    require_run_and_optional_step_up(&state, &principal, run_id, step_up, "payslip issuance")
        .await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();

    // Delivery and final authorization share one commit: refusals expose no payslip.
    let summary = with_audits::<_, PayslipDeliverySummary, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            let (run, lines) = lifecycle::load_payslip_issuance_in_tx(tx, run_id)
                .await
                .map_err(RestError::from_lifecycle)?;
            let mut events = Vec::new();
            // Stable recipient/line keys preserve deduplication on retries.
            let mut deliveries: Vec<(Uuid, Uuid, Uuid)> = Vec::with_capacity(lines.len());
            for line in &lines {
                let payload = payslip_payload::build(run_id, &run, line);
                let doc = NewInboxDoc::new(
                    InboxDocKind::Payslip,
                    &format!(
                        "임금명세서 {} ~ {} · {}",
                        run.period_start, run.period_end, line.employee_display_name
                    ),
                    None,
                    None,
                    Some("payroll_run"),
                    Some(&run_id.to_string()),
                    payload,
                )
                .map_err(RestError::from_kernel)?;
                let (summary, emit_events) = emit_inbox_doc_in_tx(
                    tx,
                    org,
                    EmitInboxDocCommand {
                        actor: Some(actor),
                        recipient: UserId::from_uuid(line.recipient_user_id),
                        doc,
                        dedup_key: Some(format!("payroll-run:{run_id}:line:{}", line.line_id)),
                        trace: TraceContext::generate(),
                        occurred_at: OffsetDateTime::now_utc(),
                    },
                )
                .await
                .map_err(RestError::from_inbox)?;
                events.extend(emit_events);
                deliveries.push((line.line_id, line.employee_id, *summary.id.as_uuid()));
            }

            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            lifecycle::record_payslip_deliveries_in_tx(tx, run_id, &deliveries)
                .await
                .map_err(RestError::from_lifecycle)?;
            let summary = lifecycle::payslip_delivery_in_tx(tx, run_id, None, None)
                .await
                .map_err(RestError::from_lifecycle)?
                .ok_or_else(|| {
                    RestError::new(StatusCode::NOT_FOUND, "not_found", "run not found")
                })?;
            events.push(audit_event(
                actor,
                org,
                "payroll_run.payslip_issue",
                "payroll_draft_run",
                run_id,
                Some(json!({
                    "issued": summary.issued,
                    "unlinked_count": summary.unlinked_employees.len(),
                })),
            )?);
            Ok((summary, events))
        })
    })
    .await?;
    Ok(Json(summary).into_response())
}

pub(crate) async fn get_payslip_delivery(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Query(params): Query<PageParams>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let summary =
        with_audits::<_, Option<PayslipDeliverySummary>, RestError>(&pool, org, move |tx| {
            Box::pin(async move {
                require_run_in_tx(tx, org, actor, Feature::PayrollRunRead, run_id).await?;
                let summary =
                    lifecycle::payslip_delivery_in_tx(tx, run_id, params.limit, params.offset)
                        .await
                        .map_err(RestError::from_lifecycle)?;
                let events = if summary.is_some() {
                    vec![audit_event(
                        actor,
                        org,
                        "payroll_run.payslip_delivery_read",
                        "payroll_draft_run",
                        run_id,
                        None,
                    )?]
                } else {
                    Vec::new()
                };
                Ok((summary, events))
            })
        })
        .await?;
    let summary = summary
        .ok_or_else(|| RestError::new(StatusCode::NOT_FOUND, "not_found", "run not found"))?;
    Ok(Json(summary).into_response())
}
