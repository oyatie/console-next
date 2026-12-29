// SPDX-License-Identifier: LicenseRef-Proprietary
//! Canonical approval inbox; source records remain authoritative.
use crate::action_inbox::error::InboxError;
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    routing::{get, post},
};
use console_kernel_core::KernelError;
use console_leave_adapter_postgres::PgLeaveStore;
use console_orgchange_adapter_postgres::PgOrgChangeStore;
use console_platform_auth::PasskeyService;
use console_platform_authz::Principal;
use serde::Deserialize;
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

mod bank_account_review;
mod bulk;
mod decision;
mod decision_request;
mod document;
mod leave;
mod leave_decision;
mod leave_document;
pub(crate) mod leave_other_days;
pub(crate) mod leave_query;
mod leave_sole_holder;
mod leave_sole_review;
mod org_change;
mod payroll_run;
mod payroll_run_decide;
mod payroll_run_detail;
mod payroll_run_facts;
mod payroll_run_offer;
#[cfg(feature = "payroll")]
mod payroll_run_review;
#[cfg(feature = "payroll")]
mod payroll_run_sole_holder;
pub(crate) mod sole_holder_review;
mod sources;

pub const APPROVALS_PATH: &str = "/api/v1/approvals";
pub const BULK_DECISION_PATH: &str = "/api/v1/approvals/bulk-decision";
pub const APPROVAL_PATH: &str = "/api/v1/approvals/{id}";
pub const DECISION_PATH: &str = "/api/v1/approvals/{id}/decision";
pub const SOLE_HOLDER_REVIEW_PATH: &str = "/api/v1/approvals/{id}/sole-holder-review";
pub const ROUTE_PATHS: &[&str] = &[
    APPROVALS_PATH,
    BULK_DECISION_PATH,
    APPROVAL_PATH,
    DECISION_PATH,
    SOLE_HOLDER_REVIEW_PATH,
];

#[derive(Clone)]
struct Approvals {
    pool: sqlx::PgPool,
    org_changes: PgOrgChangeStore,
    /// Present only while leave approval is released.
    leave: Option<PgLeaveStore>,
    passkey_step_up: Option<PasskeyService>,
}

const BOXES: [&str; 5] = ["pending", "upcoming", "requested", "reference", "completed"];

#[derive(Deserialize)]
struct ListQuery {
    #[serde(rename = "box")]
    box_name: String,
    q: Option<String>,
    source: Option<String>,
    focus: Option<String>,
    cursor: Option<String>,
    limit: Option<usize>,
}

pub fn router(
    pool: sqlx::PgPool,
    org_changes: PgOrgChangeStore,
    leave: Option<PgLeaveStore>,
    verifier: Option<console_platform_auth::JwtVerifier>,
    passkey_step_up: Option<PasskeyService>,
    released: bool,
) -> Router {
    console_platform_request_context::with_request_context(
        Router::new()
            .route(APPROVALS_PATH, get(list))
            .route(BULK_DECISION_PATH, post(bulk::post))
            .route(APPROVAL_PATH, get(document::get))
            .route(DECISION_PATH, post(decision::post))
            .route(
                SOLE_HOLDER_REVIEW_PATH,
                post(sole_holder_review).layer(axum::middleware::map_request(untyped_when_empty)),
            )
            .route_layer(axum::middleware::from_fn(
                move |request: axum::extract::Request, next: axum::middleware::Next| async move {
                    if !released {
                        return Err(InboxError::from(KernelError::not_found(
                            "approval feature not found",
                        )));
                    }
                    Ok(next.run(request).await)
                },
            ))
            .with_state(Approvals {
                pool: pool.clone(),
                org_changes,
                leave,
                passkey_step_up,
            }),
        verifier,
        pool,
    )
}

use sole_holder_review::{acknowledge as sole_holder_review, untyped_when_empty};

/// The sole-holder review's body: the reviewer's passkey step-up, bound to the exception.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SoleHolderReviewBody {
    step_up: Option<console_platform_auth::MobilePasskeyStepUpEnvelope>,
}

async fn list(
    State(Approvals {
        pool,
        org_changes,
        leave,
        ..
    }): State<Approvals>,
    Extension(principal): Extension<Principal>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, InboxError> {
    if !BOXES.contains(&q.box_name.as_str()) || !(1..=100).contains(&q.limit.unwrap_or(50)) {
        return Err(KernelError::validation("invalid approval query").into());
    }
    let after = q.cursor.as_deref().map(decode_cursor).transpose()?;
    let result = console_platform_db::with_org_locking_snapshot::<_, _, crate::error::AppError>(
        &pool,
        principal.org_id,
        move |tx| {
            Box::pin(async move {
                let visible =
                    org_change::visible(tx, &principal, org_change::StepDecisionScope::Submitted)
                        .await
                        .map_err(|e| crate::error::AppError::Internal(e.to_string()))?;
                let tenant_read = visible.first().is_some_and(|row| row.tenant_read);
                let mut org_page = org_change::page(tx, &principal, &q, after, visible)
                    .await
                    .map_err(|e| crate::error::AppError::Internal(e.to_string()))?;
                let viewer = *principal.user_id.as_uuid();
                for doc in org_page
                    .items
                    .iter_mut()
                    .map(|item| &mut item.document)
                    .chain(org_page.focused.iter_mut())
                {
                    document::conceal_participants(doc, viewer, !tenant_read);
                }
                let pay_page = payroll_run::page(tx, &principal, &q, after)
                    .await
                    .map_err(|e| crate::error::AppError::Internal(e.to_string()))?;
                let mut pages = vec![org_page, pay_page];
                if leave.is_some() {
                    pages.push(
                        leave::page(tx, &principal, &q, after)
                            .await
                            .map_err(|e| crate::error::AppError::Internal(e.to_string()))?,
                    );
                }
                let mut merged = sources::merge_bounded_pages(pages, &q);
                // Due dates and delegate marks show with the returns release; their board is
                // not approved before it.
                if !org_changes.releases().returns {
                    let strip = |document: &mut Value| {
                        if let Some(fields) = document.as_object_mut() {
                            fields.remove("due_at");
                            fields.remove("delegated_from");
                        }
                    };
                    merged["items"]
                        .as_array_mut()
                        .into_iter()
                        .flatten()
                        .for_each(strip);
                    strip(&mut merged["focused"]);
                }
                Ok(merged)
            })
        },
    )
    .await
    .map_err(db)?;
    Ok(Json(result))
}

fn decode_cursor(value: &str) -> Result<(OffsetDateTime, Uuid), KernelError> {
    let parsed = value.split_once('~').and_then(|(stamp, id)| {
        Some((
            OffsetDateTime::from_unix_timestamp_nanos(stamp.parse().ok()?).ok()?,
            Uuid::parse_str(id).ok()?,
        ))
    });
    parsed.ok_or_else(|| KernelError::validation("invalid approval cursor"))
}

fn db(error: impl std::fmt::Display) -> KernelError {
    tracing::error!(error = %error, "approval projection unavailable");
    KernelError::internal("approval projection unavailable")
        .with_code("approvals.projection_unavailable")
}
