// SPDX-License-Identifier: LicenseRef-Proprietary
//! One answer for one exception of a run, or for several together.
use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use console_payroll_adapter_postgres::lifecycle::{LifecycleError, PayrollException};
use console_platform_authz::Feature;
use console_platform_db::with_audits;
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeSet;
use uuid::Uuid;

use crate::access::require_run_in_tx;
use crate::lifecycle::audit_event;
use crate::{PayrollRestState, RestError, principal_from_headers};

/// One answer for the most exceptions a page lists.
const RESOLVED_TOGETHER: usize = 500;

#[derive(Debug, Deserialize)]
pub(crate) struct ResolveExceptionBody {
    pub(crate) action: String,
    pub(crate) reason: Option<String>,
    pub(crate) expected_version: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Action {
    Confirm,
    Hold,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResolveExceptionsBody {
    exception_ids: BTreeSet<Uuid>,
    action: Action,
    reason: Option<String>,
    expected_version: Option<String>,
}

pub(crate) async fn resolve_exception(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path((run_id, exception_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<ResolveExceptionBody>,
) -> Result<Response, RestError> {
    let mut resolved = resolve(&state, &headers, run_id, [exception_id].into(), body).await?;
    Ok(Json(resolved.pop()).into_response())
}

/// Gives several exceptions one answer: all of them, or none.
pub(crate) async fn resolve_exceptions(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Json(body): Json<ResolveExceptionsBody>,
) -> Result<Response, RestError> {
    if !(1..=RESOLVED_TOGETHER).contains(&body.exception_ids.len()) {
        return Err(RestError::from_lifecycle(LifecycleError::Validation(
            format!("name 1 to {RESOLVED_TOGETHER} exceptions"),
        )));
    }
    let answer = ResolveExceptionBody {
        action: match body.action {
            Action::Confirm => "CONFIRM",
            Action::Hold => "HOLD",
        }
        .to_owned(),
        reason: body.reason,
        expected_version: body.expected_version,
    };
    let resolved = resolve(&state, &headers, run_id, body.exception_ids, answer).await?;
    Ok(Json(json!({ "resolved": resolved.len() })).into_response())
}

async fn resolve(
    state: &PayrollRestState,
    headers: &HeaderMap,
    run_id: Uuid,
    exceptions: BTreeSet<Uuid>,
    answer: ResolveExceptionBody,
) -> Result<Vec<PayrollException>, RestError> {
    let principal = principal_from_headers(state, headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    with_audits::<_, Vec<PayrollException>, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            let resolved = crate::run_calculation::resolve_exceptions_in_tx(
                tx,
                run_id,
                exceptions,
                *actor.as_uuid(),
                &answer,
            )
            .await
            .map_err(RestError::from_lifecycle)?;
            let events = resolved.iter().map(|exception| {
                audit_event(
                    actor,
                    org,
                    "payroll_run.exception_resolve",
                    "payroll_run_exception",
                    exception.id,
                    Some(json!({
                        "run_id": run_id,
                        "action": answer.action,
                        "reason": exception.resolved_reason,
                        "status": exception.status,
                        "detail": exception.detail,
                    })),
                )
            });
            let events = events.collect::<Result<_, _>>()?;
            Ok((resolved, events))
        })
    })
    .await
}
