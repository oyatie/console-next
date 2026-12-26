// SPDX-License-Identifier: LicenseRef-Proprietary
//! The review a decision taken alone on a sole-holder exception is due: an inbox item for the
//! other people who could have decided it, until one of them records it with a passkey step-up
//! bound to the exception. Whoever decided never clears it, on any of their accounts, and neither
//! does an account not linked to its person: it waits for a second person. Each source names who
//! may review it.
use super::*;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use console_kernel_core::{AuditAction, AuditEvent, OrgId, TraceContext, UserId};
use console_platform_auth::{
    MobilePasskeyStepUpBinding, MobilePasskeyStepUpEnvelope, MobileStepUpActionKind,
};
use console_platform_authz::cedar_pbac::actions::independent_people::{Refusal, refusal_in_tx};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};

type Tx<'a> = Transaction<'a, Postgres>;

/// What a reviewer's passkey signs, bound to the exception it reviews.
const REVIEW_PAYLOAD: &str = r#"{"acknowledged":true}"#;

/// A refusal with its own status, or the database failing under it.
pub(crate) enum ReviewError {
    Kernel(KernelError),
    Db(console_platform_db::DbError),
    Http(StatusCode, &'static str, &'static str),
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
            ReviewError::Http(_, _, message) => KernelError::internal(message),
        }
    }
}

impl IntoResponse for ReviewError {
    fn into_response(self) -> Response {
        match self {
            Self::Http(status, code, message) => {
                crate::http::error::error_response(status, code, message.to_owned(), None)
            }
            other => InboxError::from(KernelError::from(other)).into_response(),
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

/// The independence a review needs: whoever decided, on any of their accounts, is refused with
/// `own`; an account not linked to its person, with `unbound`.
pub(super) async fn refuse_dependent(
    tx: &mut Tx<'_>,
    (requester, actor): (Uuid, Uuid),
    (own, unbound): (KernelError, KernelError),
) -> Result<(), ReviewError> {
    match refusal_in_tx(tx.as_mut(), Some(requester), actor).await {
        Some(Refusal::SamePerson) => Err(own.into()),
        Some(Refusal::IdentityUnbound) => Err(unbound.into()),
        None => Ok(()),
    }
}

/// Records `actor`'s review of `exception`, once. A repeat answers as done without a second
/// passkey ceremony; otherwise the reviewer's step-up bound to the exception is verified and
/// spent: 428 without one, 403 `step_up_failed` for one that fails or binds anything else.
pub(super) async fn record(
    tx: &mut Tx<'_>,
    (passkeys, step_up): (Option<PasskeyService>, Option<MobilePasskeyStepUpEnvelope>),
    (org, actor): (OrgId, UserId),
    exception: Uuid,
    mut snapshot: Value,
) -> Result<(Value, Vec<AuditEvent>), ReviewError> {
    let done = json!({"id": exception, "status": "REVIEWED"});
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
        return Ok((done, Vec::new()));
    }
    let envelope = step_up.ok_or(ReviewError::Http(
        StatusCode::PRECONDITION_REQUIRED,
        "passkey_step_up_required",
        "reviewing a decision taken alone requires a passkey step-up bound to it",
    ))?;
    let passkeys = passkeys.ok_or(ReviewError::Http(
        StatusCode::SERVICE_UNAVAILABLE,
        "unavailable",
        "passkey step-up is not configured for approvals",
    ))?;
    let binding = MobilePasskeyStepUpBinding::bound(
        MobileStepUpActionKind::ExceptionDecide,
        exception,
        hex::encode(Sha256::digest(REVIEW_PAYLOAD.as_bytes())),
    );
    let assertion = passkeys
        .verify_and_record_step_up_in_tx(tx, envelope, *actor.as_uuid(), &binding)
        .await
        .map_err(|_| KernelError::forbidden("step_up_failed").with_code("step_up_failed"))?;
    snapshot["stepUpAssertionId"] = json!(assertion);
    let event = AuditEvent::new(
        Some(actor),
        AuditAction::new("exception.review")?,
        "governed_exception",
        exception.to_string(),
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_org(org)
    .with_snapshots(None, Some(snapshot));
    Ok((done, vec![event]))
}

/// The inbox items `principal` may review, consumed by `as_of`, from every source. A review of leave waits
/// while leave approval is not released: the leave it is about does not open then.
pub(crate) async fn items(
    tx: &mut Tx<'_>,
    principal: &Principal,
    as_of: OffsetDateTime,
    leave_released: bool,
) -> Result<Vec<console_action_inbox_application::ActionInboxSourceItem>, KernelError> {
    let mut items = super::bank_account_review::items(tx, principal, as_of).await?;
    if leave_released {
        items.extend(super::leave_sole_review::items(tx, principal, as_of).await?);
    }
    #[cfg(feature = "payroll")]
    items.extend(super::payroll_run_review::items(tx, principal, as_of).await?);
    items.sort_by_key(|item| item.created_at);
    Ok(items)
}

/// A request without a body is one without a type either, so it asks for the step-up instead of
/// being refused as malformed JSON.
pub(super) async fn untyped_when_empty(
    mut request: axum::extract::Request,
) -> axum::extract::Request {
    use axum::body::HttpBody as _;
    if request.body().is_end_stream() {
        request
            .headers_mut()
            .remove(axum::http::header::CONTENT_TYPE);
    }
    request
}

/// Records the review of a decision taken alone, once; a repeat changes nothing. Every source's
/// review takes the body's passkey step-up and writes its own audit event.
pub(super) async fn acknowledge(
    State(state): State<Approvals>,
    Extension(principal): Extension<Principal>,
    Path(key): Path<String>,
    body: Option<Json<SoleHolderReviewBody>>,
) -> Response {
    let Json(body) = body.unwrap_or_default();
    if let Some(raw) = key.strip_prefix("bank_account_confirm:") {
        return super::bank_account_review::acknowledge(&state, principal, raw, body.step_up)
            .await
            .into_response();
    }
    if let Some(raw) = key.strip_prefix("leave_sole_holder:") {
        return super::leave_sole_review::acknowledge(&state, principal, raw, body.step_up)
            .await
            .into_response();
    }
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
    InboxError::from(super::document::missing()).into_response()
}
