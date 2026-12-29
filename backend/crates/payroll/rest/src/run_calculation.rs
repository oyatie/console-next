// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::access::require_run_in_tx;
use crate::lifecycle::audit_event;
use crate::run_detail::run_detail_in_tx;
use crate::{PayrollRestState, RestError, principal_from_headers};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use console_payroll_adapter_postgres::{PayrollRunDetail, lifecycle};
use console_platform_authz::Feature;
use console_platform_db::with_audits;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CalculateBody {
    wage_sources: Vec<lifecycle::wage_sources::WageSourceRow>,
}

/// Whether people pay a pension they do not owe.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PensionWish {
    employee_ids: Vec<Uuid>,
    wished: bool,
}

pub(crate) async fn calculate_run(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
) -> Result<Response, RestError> {
    calculate(state, headers, run_id, None, None).await
}

pub(crate) async fn pension_wish(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Json(wish): Json<PensionWish>,
) -> Result<Response, RestError> {
    calculate(state, headers, run_id, None, Some(wish)).await
}

pub(crate) async fn calculate_with_sources(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Json(body): Json<CalculateBody>,
) -> Result<Response, RestError> {
    calculate(state, headers, run_id, Some(body), None).await
}

async fn calculate(
    state: PayrollRestState,
    headers: HeaderMap,
    run_id: Uuid,
    body: Option<CalculateBody>,
    wish: Option<PensionWish>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let calc_options = lifecycle::CalculateRunOptions {
        use_taxable_basis: state.is_released("payroll-taxable-basis"),
        use_contract_fallback: state.is_released("payroll-contract-fallback"),
    };
    let pool = state.store.pool().clone();
    let detail = with_audits::<_, PayrollRunDetail, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            let mut claims: Vec<_> = body
                .iter()
                .flat_map(|input| &input.wage_sources)
                .filter_map(|row| row.reconciliation.as_ref())
                .flat_map(|reconciliation| &reconciliation.items)
                .collect();
            if claims.len() > 1000 {
                return Err(RestError::from_lifecycle(
                    lifecycle::LifecycleError::Validation(
                        "at most 1000 overtime intervals per upload".into(),
                    ),
                ));
            }
            claims.sort_by_key(|item| (item.work.work_date, item.work.employee_id));
            let days: Vec<_> = claims.iter().map(|item| item.work.work_date).collect();
            lock_months(tx, run_id, &days)
                .await
                .map_err(RestError::from_lifecycle)?;
            // A month reopened and locked again since the run read it gets its new snapshot
            // here, under the month locks and before the run's, as a close takes them.
            crate::closed_attendance::ensure_in_tx(tx, org, actor, run_id).await?;
            let mut events = Vec::new();
            if let Some(PensionWish {
                employee_ids,
                wished,
            }) = wish
            {
                if !(1..=1000).contains(&employee_ids.len()) {
                    return Err(RestError::from_lifecycle(
                        lifecycle::LifecycleError::Validation("1 to 1000 people per answer".into()),
                    ));
                }
                lifecycle::not_insured::wish_in_tx(tx, run_id, &employee_ids, wished)
                    .await
                    .map_err(RestError::from_lifecycle)?;
                for employee_id in employee_ids {
                    let noted = json!({ "employee_id": employee_id, "wished": wished });
                    let action = "payroll_run.pension_wish";
                    let of = "payroll_draft_run";
                    events.push(audit_event(actor, org, action, of, run_id, Some(noted))?);
                }
            }
            let verified: Vec<Uuid> = if let Some(input) = &body {
                lifecycle::wage_sources::record_wage_sources_in_tx(
                    tx,
                    run_id,
                    *actor.as_uuid(),
                    &input.wage_sources,
                )
                .await
                .map_err(RestError::from_lifecycle)?;
                let claims: Vec<_> = claims
                    .iter()
                    .map(|claim| (&claim.work, claim.pay_component.as_str()))
                    .collect();
                if !verify_overtime(tx, *org.as_uuid(), &claims)
                    .await
                    .map_err(RestError::from_lifecycle)?
                {
                    return Err(RestError::from_lifecycle(
                        lifecycle::LifecycleError::InvalidState(
                            "overtime evidence no longer covers this work interval".into(),
                        ),
                    ));
                }
                input
                    .wage_sources
                    .iter()
                    .map(|row| row.employee_id)
                    .collect()
            } else {
                Vec::new()
            };
            let outcome = lifecycle::calculate_run_with_options_in_tx(tx, run_id, calc_options)
                .await
                .map_err(RestError::from_lifecycle)?;
            refresh_holds(tx, run_id)
                .await
                .map_err(RestError::from_lifecycle)?;
            if !verified.is_empty() {
                lifecycle::wage_sources::confirm_calculated_in_tx(tx, run_id, &verified)
                    .await
                    .map_err(RestError::from_lifecycle)?;
            }
            let detail = run_detail_in_tx(tx, run_id).await?;
            events.push(audit_event(
                actor,
                org,
                "payroll_run.calculate",
                "payroll_draft_run",
                run_id,
                Some(json!({
                    "version": outcome.version,
                    "calculated_lines": outcome.calculated_lines,
                    "verified_wage_rows": verified.len(),
                    "blocked_lines": outcome.blocked_lines,
                    "exceptions_created": outcome.exceptions_created,
                    "retracted_lines": outcome.attendance.retracted,
                    "restored_lines": outcome.attendance.restored,
                    "paid_elsewhere_lines": outcome.attendance.paid_elsewhere,
                })),
            )?);
            Ok((detail, events))
        })
    })
    .await?;
    Ok(Json(detail).into_response())
}

pub const OVERTIME_CHECKS: lifecycle::overtime::OvertimeChecks =
    lifecycle::overtime::OvertimeChecks {
        lock_months,
        source: verify_overtime,
        refresh_holds,
    };

/// Takes every attendance month the run's overtime checks read, with `days` not stored on it
/// yet, before the run's row: a calculation and a close take them in that order too. A day after
/// the run's attendance period is refused and locks nothing.
pub(crate) fn lock_months<'a, 'c>(
    tx: &'a mut sqlx::Transaction<'c, sqlx::Postgres>,
    run: Uuid,
    days: &'a [time::Date],
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<(), lifecycle::LifecycleError>> + Send + 'a>,
> {
    Box::pin(async move {
        let Some((org, first, last, mut checked)) =
            lifecycle::overtime_holds::checked_days(tx, run).await?
        else {
            return Ok(());
        };
        if days.iter().any(|day| *day > last) {
            return Err(lifecycle::LifecycleError::Validation(
                "invalid work interval or overtime amount".into(),
            ));
        }
        checked.extend(days);
        console_attendance_adapter_postgres::lock_payroll_months(tx, org, first, last, &checked)
            .await
            .map_err(attendance_error)
    })
}

/// Resolves exceptions together, or none, under the months a carried hold is checked in.
pub(crate) async fn resolve_exceptions_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    run: Uuid,
    exceptions: impl IntoIterator<Item = Uuid>,
    actor: Uuid,
    answer: &crate::lifecycle_exceptions::ResolveExceptionBody,
) -> Result<Vec<lifecycle::PayrollException>, lifecycle::LifecycleError> {
    lock_months(tx, run, &[]).await?;
    let (action, reason) = (&answer.action, answer.reason.as_deref());
    let version = answer.expected_version.as_deref().unwrap_or_default();
    lifecycle::resolve_exceptions_in_tx(tx, run, exceptions, actor, action, reason, version).await
}

fn refresh_holds<'a, 'c>(
    tx: &'a mut sqlx::Transaction<'c, sqlx::Postgres>,
    run: Uuid,
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<bool, lifecycle::LifecycleError>> + Send + 'a>,
> {
    Box::pin(async move {
        let regular: bool = sqlx::query_scalar(
            "SELECT kind IS DISTINCT FROM 'EXIT_SETTLEMENT' FROM payroll_draft_runs WHERE id=$1",
        )
        .bind(run)
        .fetch_one(tx.as_mut())
        .await?;
        if !regular {
            return Ok(false);
        }
        let period = lifecycle::overtime_holds::attendance_period(tx, run).await?;
        let (holds, declared) = console_attendance_adapter_postgres::payroll_holds_for_employees(
            tx,
            period.org,
            &period.employees,
            period.first,
            period.last,
            period.cutoff,
        )
        .await
        .map_err(attendance_error)?;
        lifecycle::overtime_holds::sync_in_tx(tx, run, &holds, &declared).await
    })
}
pub(crate) fn attendance_error(
    err: console_attendance_adapter_postgres::ScheduleStoreError,
) -> lifecycle::LifecycleError {
    tracing::error!(error=%err,"overtime evidence read failed");
    lifecycle::LifecycleError::from(sqlx::Error::Protocol(
        "overtime evidence read failed".into(),
    ))
}

pub fn verify_overtime<'a, 'c>(
    tx: &'a mut sqlx::Transaction<'c, sqlx::Postgres>,
    org: Uuid,
    claims: &'a [(
        &'a console_attendance_application::overtime::OvertimeWorkSource,
        &'a str,
    )],
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<bool, lifecycle::LifecycleError>> + Send + 'a>,
> {
    Box::pin(async move {
        console_attendance_adapter_postgres::verify_overtime_components(tx, org, claims)
            .await
            .map_err(attendance_error)
    })
}

#[derive(Deserialize)]
pub(crate) struct ReceiptParams {
    employee_id: Uuid,
}
pub(crate) async fn overtime_receipts(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run): Path<Uuid>,
    axum::extract::Query(params): axum::extract::Query<ReceiptParams>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let rows =
        with_audits::<_, Vec<serde_json::Value>, RestError>(state.store.pool(), org, move |tx| {
            Box::pin(async move {
                require_run_in_tx(tx, org, actor, Feature::PayrollRunRead, run).await?;
                let rows = lifecycle::overtime::receipts_in_tx(tx, run, params.employee_id)
                    .await
                    .map_err(RestError::from_lifecycle)?;
                let event = audit_event(
                    actor,
                    org,
                    "payroll_run.overtime_receipts_read",
                    "payroll_draft_run",
                    run,
                    None,
                )?;
                Ok((rows, vec![event]))
            })
        })
        .await?;
    Ok(Json(rows).into_response())
}
