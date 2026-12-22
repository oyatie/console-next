// SPDX-License-Identifier: LicenseRef-Proprietary
//! The review a decision taken alone on a sole-holder exception is due: an inbox item for the
//! other people who could have decided it, until one of them records it. Whoever decided never
//! clears it, alone or not: it waits for a second person. Each source names who may review it.
use super::*;
use console_kernel_core::{AuditAction, AuditEvent, OrgId, TraceContext};
use serde_json::json;
use sqlx::{Postgres, Transaction};

type Tx<'a> = Transaction<'a, Postgres>;

/// A refusal with its own status, or the database failing under it.
pub(crate) enum ReviewError {
    Kernel(KernelError),
    Db(console_platform_db::DbError),
}

impl From<KernelError> for ReviewError {
    fn from(value: KernelError) -> Self {
        Self::Kernel(value)
    }
}

impl From<console_platform_db::DbError> for ReviewError {
    fn from(value: console_platform_db::DbError) -> Self {
        Self::Db(value)
    }
}

impl From<ReviewError> for KernelError {
    fn from(value: ReviewError) -> Self {
        match value {
            ReviewError::Kernel(error) => error,
            ReviewError::Db(error) => {
                tracing::error!(%error, "sole-holder review failed");
                KernelError::internal("sole-holder review unavailable")
            }
        }
    }
}

/// A spent sole-holder exception of one rule nobody has reviewed yet. Org change and period
/// unlocks keep their own reviews, so the rule is always named.
macro_rules! unreviewed {
    ($rule:literal, $subject:literal) => {
        concat!(
            "e.rule_code='", $rule, "' AND e.subject_type='", $subject, "' AND e.fallback_kind='SOLE_HOLDER' \
             AND e.consumed_at IS NOT NULL AND NOT EXISTS (SELECT 1 FROM audit_events a WHERE a.org_id=e.org_id \
               AND a.target_type='governed_exception' AND a.target_id=e.id::text AND a.action='exception.review')"
        )
    };
}
pub(super) use unreviewed;

/// Whether `actor` decided: their account, or another account of the same person.
pub(super) async fn is_approver(
    tx: &mut Tx<'_>,
    org: OrgId,
    actor: Uuid,
    (requester, person): (Uuid, Option<Uuid>),
) -> Result<bool, KernelError> {
    if actor == requester {
        return Ok(true);
    }
    let mine: Option<Uuid> =
        sqlx::query_scalar("SELECT person_id FROM users WHERE org_id = $1 AND id = $2")
            .bind(org.as_uuid())
            .bind(actor)
            .fetch_optional(tx.as_mut())
            .await
            .map_err(|_| KernelError::internal("sole-holder reviewers unavailable"))?
            .flatten();
    Ok(person.is_some() && mine == person)
}

/// The review of `exception`, once: no event when it is already recorded.
pub(super) async fn review_events(
    tx: &mut Tx<'_>,
    (org, actor): (OrgId, console_kernel_core::UserId),
    exception: Uuid,
    snapshot: Value,
) -> Result<Vec<AuditEvent>, KernelError> {
    let reviewed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM audit_events WHERE org_id = $1 AND target_type = 'governed_exception' \
           AND target_id = $2 AND action = 'exception.review')",
    )
    .bind(org.as_uuid())
    .bind(exception.to_string())
    .fetch_one(tx.as_mut())
    .await
    .map_err(|_| KernelError::internal("sole-holder review unavailable"))?;
    if reviewed {
        return Ok(Vec::new());
    }
    Ok(vec![
        AuditEvent::new(
            Some(actor),
            AuditAction::new("exception.review")?,
            "governed_exception",
            exception.to_string(),
            TraceContext::generate(),
            OffsetDateTime::now_utc(),
        )
        .with_org(org)
        .with_snapshots(None, Some(snapshot)),
    ])
}

/// The inbox items `principal` may review, consumed by `as_of`, from every source.
pub(crate) async fn items(
    tx: &mut Tx<'_>,
    principal: &Principal,
    as_of: OffsetDateTime,
) -> Result<Vec<console_action_inbox_application::ActionInboxSourceItem>, KernelError> {
    let mut items = super::bank_account_review::items(tx, principal, as_of).await?;
    #[cfg(feature = "payroll")]
    items.extend(super::payroll_run_review::items(tx, principal, as_of).await?);
    items.sort_by_key(|item| item.created_at);
    Ok(items)
}

/// Records the review of a decision taken alone, once; a repeat changes nothing. Each source's
/// review writes its own audit event; a payroll step's review takes the body's passkey step-up.
pub(super) async fn acknowledge(
    State(state): State<Approvals>,
    Extension(principal): Extension<Principal>,
    Path(key): Path<String>,
    body: Result<Json<SoleHolderReviewBody>, axum::extract::rejection::JsonRejection>,
) -> axum::response::Response {
    use axum::extract::rejection::JsonRejection;
    use axum::response::IntoResponse;
    // A bank confirmation's review takes no body, whatever a client sends with it.
    if let Some(raw) = key.strip_prefix("bank_account_confirm:") {
        return super::bank_account_review::acknowledge(&state.pool, principal, raw)
            .await
            .into_response();
    }
    let body = match body {
        Ok(Json(body)) => body,
        // No body at all: the payroll review then asks for its step-up.
        Err(JsonRejection::MissingJsonContentType(_)) => SoleHolderReviewBody::default(),
        Err(rejection) => return rejection.into_response(),
    };
    #[cfg(feature = "payroll")]
    return super::payroll_run_review::acknowledge(
        State(state),
        Extension(principal),
        Path(key),
        Json(body),
    )
    .await
    .into_response();
    #[cfg(not(feature = "payroll"))]
    {
        // Without payroll there is no run step to review; the body is parsed for its shape alone.
        drop(body.step_up);
        InboxError::from(super::document::missing()).into_response()
    }
}

/// The answer to a recorded review.
pub(super) fn reviewed(exception: Uuid) -> Value {
    json!({"id": exception, "status": "REVIEWED"})
}
