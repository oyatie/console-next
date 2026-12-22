// SPDX-License-Identifier: LicenseRef-Proprietary
//! The review a payroll approval step decided by its only holder is due: an inbox item, by the
//! step's exception, for everyone else who could decide that step, until one of them records
//! it with a passkey step-up. Neither the approver nor the run's submitter ever clears it, nor
//! does anyone who decided an earlier step of its round, nor anyone while their account, or the
//! approver's or submitter's, is not linked to its person: it waits for a second person.
use super::*;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use console_action_inbox_application::{ActionInboxLink, ActionInboxSourceItem};
use console_kernel_core::{AuditAction, AuditEvent, OrgId, TraceContext};
use console_payroll_adapter_postgres::approval_steps::decides_step_in_tx;
use console_platform_auth::{MobilePasskeyStepUpBinding, MobileStepUpActionKind};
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
                tracing::error!(%error, "payroll review failed");
                KernelError::internal("payroll review unavailable")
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

/// A spent payroll sole-holder exception nobody has reviewed yet.
macro_rules! unreviewed {
    () => {
        "e.rule_code='PAYROLL_RUN_SOLE_HOLDER' AND e.subject_type='PAYROLL_RUN' AND e.fallback_kind='SOLE_HOLDER' \
         AND e.consumed_at IS NOT NULL AND NOT EXISTS (SELECT 1 FROM audit_events a WHERE a.org_id=e.org_id \
           AND a.target_type='governed_exception' AND a.target_id=e.id::text AND a.action='exception.review')"
    };
}

/// Who submitted the run for the round of the step `s` the exception `e` approved: the run's
/// submitter while that round is its latest, else the last submission recorded before the
/// approval.
macro_rules! round_submitter {
    () => {
        "CASE WHEN r.submitted_by IS NOT NULL AND s.round = (SELECT max(l.round) \
           FROM payroll_run_approval_steps l WHERE l.org_id = s.org_id AND l.run_id = s.run_id) \
         THEN r.submitted_by ELSE (SELECT a.actor FROM audit_events a WHERE a.org_id = e.org_id \
           AND a.action = 'payroll_run.submit' AND a.target_type = 'payroll_draft_run' \
           AND a.target_id = e.subject_id::text AND a.occurred_at <= e.consumed_at \
           ORDER BY a.occurred_at DESC LIMIT 1) END"
    };
}

/// Why someone who could decide the step may still not record its review.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bar {
    /// They approved it, as this account or as the same person.
    Approver,
    /// They submitted the run, or decided an earlier step of its round, so they could not
    /// decide this step.
    NoSay,
    /// Their own account is not linked to its person.
    Unbound,
    /// The approver's or submitter's account is not linked to its person, so whether the
    /// reviewer is someone else cannot be known.
    PartyUnbound,
}

/// What bars `actor` from reviewing the approval `approver` made of `step` on a run `submitter`
/// submitted.
async fn bar(
    tx: &mut Tx<'_>,
    actor: Uuid,
    (step, approver, submitter): (Uuid, Uuid, Option<Uuid>),
) -> Option<Bar> {
    if actor == approver {
        return Some(Bar::Approver);
    }
    if submitter == Some(actor) {
        return Some(Bar::NoSay);
    }
    if refusal_in_tx(tx.as_mut(), Some(actor), actor).await == Some(Refusal::IdentityUnbound) {
        return Some(Bar::Unbound);
    }
    let mut unbound = false;
    for (party, same) in [(Some(approver), Bar::Approver), (submitter, Bar::NoSay)] {
        let Some(party) = party else { continue };
        match refusal_in_tx(tx.as_mut(), Some(party), actor).await {
            Some(Refusal::SamePerson) => return Some(same),
            Some(Refusal::IdentityUnbound) => unbound = true,
            None => {}
        }
    }
    // As the sole-holder offer counts who could decide the step; a failed read bars.
    let earlier: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_run_approval_steps s JOIN payroll_run_approval_steps x \
           ON x.org_id = s.org_id AND x.run_id = s.run_id AND x.round = s.round AND x.step_order < s.step_order \
         CROSS JOIN LATERAL public.console_decision_people(s.org_id, x.decided_by, $2) h \
         WHERE s.id = $1 AND x.decision <> 'PENDING' AND (x.decided_by = $2 OR x.acted_as_delegate_for = $2 \
           OR (h.maker_person IS NOT NULL AND h.maker_person = h.checker_person)))",
    )
    .bind(step)
    .bind(actor)
    .fetch_one(tx.as_mut())
    .await
    .unwrap_or(true);
    if earlier {
        return Some(Bar::NoSay);
    }
    unbound.then_some(Bar::PartyUnbound)
}

/// Whether `actor` could decide the step of `run` keyed `role_key` that the exception decided.
async fn may_review(
    tx: &mut Tx<'_>,
    org: OrgId,
    actor: Uuid,
    (run, role_key): (Uuid, &str),
) -> Result<bool, KernelError> {
    decides_step_in_tx(tx, *org.as_uuid(), run, actor, role_key)
        .await
        .map_err(|e| e.into_kernel_error())
}

/// The inbox items `principal` may review, consumed by `as_of`.
pub(crate) async fn items(
    tx: &mut Tx<'_>,
    principal: &Principal,
    as_of: OffsetDateTime,
) -> Result<Vec<ActionInboxSourceItem>, KernelError> {
    type Row = (
        Uuid,
        Uuid,
        Uuid,
        Uuid,
        Option<Uuid>,
        String,
        Option<OffsetDateTime>,
        OffsetDateTime,
        String,
        String,
    );
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "SELECT e.id, e.subject_id, s.id, e.requested_by, ",
        round_submitter!(),
        ", s.role_key, e.review_due_at, e.consumed_at, COALESCE(u.display_name, ''), r.source_label \
         FROM governed_exceptions e \
         JOIN payroll_run_approval_steps s ON s.org_id = e.org_id AND s.sole_holder_exception_id = e.id \
         JOIN payroll_draft_runs r ON r.org_id = e.org_id AND r.id = e.subject_id \
         LEFT JOIN person_accounts_current u ON u.org_id = e.org_id AND u.id = e.requested_by \
         WHERE e.org_id = $1 AND e.consumed_at <= $2 AND ",
        unreviewed!(),
        " ORDER BY e.consumed_at, e.id"
    ))
    .bind(principal.org_id.as_uuid())
    .bind(as_of)
    .fetch_all(tx.as_mut())
    .await
    .map_err(|_| KernelError::internal("payroll reviews unavailable"))?;
    let actor = *principal.user_id.as_uuid();
    let mut items = Vec::new();
    for (id, run, step, requester, submitter, role_key, due, consumed, name, label) in rows {
        // An unlinked approver or submitter leaves it waiting for whoever links them.
        if bar(tx, actor, (step, requester, submitter))
            .await
            .is_some_and(|bar| bar != Bar::PartyUnbound)
            || !may_review(tx, principal.org_id, actor, (run, &role_key)).await?
        {
            continue;
        }
        items.push(ActionInboxSourceItem {
            due_basis: None,
            id: format!("sole_holder_review:{id}"),
            kind: "payroll_sole_holder_review".into(),
            ref_code: String::new(),
            title: label,
            site: None,
            who: Some(name),
            due,
            submitted: Some(consumed),
            created_at: consumed,
            links: vec![ActionInboxLink {
                kind: "pay_run".into(),
                id: run.to_string(),
                label: None,
            }],
            context: None,
        });
    }
    Ok(items)
}

// console-gate: state-changing-handler
/// Records the review of a step's sole-holder exception, named by its inbox item
/// (`sole_holder_review:{exception}`), once; a repeat answers as done.
pub(super) async fn acknowledge(
    State(state): State<Approvals>,
    Extension(principal): Extension<Principal>,
    Path(key): Path<String>,
    Json(body): Json<SoleHolderReviewBody>,
) -> Result<Json<Value>, ReviewError> {
    let Some(exception) = key
        .strip_prefix("sole_holder_review:")
        .and_then(|raw| Uuid::parse_str(raw).ok())
    else {
        return Err(ReviewError::Kernel(super::document::missing()));
    };
    let (org, actor) = (principal.org_id, principal.user_id);
    let passkeys = state.passkey_step_up.clone();
    let response = console_platform_db::with_audits::<_, _, ReviewError>(&state.pool, org, move |tx| {
        Box::pin(async move {
            let record: Option<(Uuid, Uuid, Uuid, Option<Uuid>, String)> = sqlx::query_as(concat!(
                "SELECT e.subject_id, s.id, e.requested_by, ",
                round_submitter!(),
                ", s.role_key FROM governed_exceptions e \
                 JOIN payroll_run_approval_steps s ON s.org_id = e.org_id AND s.sole_holder_exception_id = e.id \
                 JOIN payroll_draft_runs r ON r.org_id = e.org_id AND r.id = e.subject_id \
                 WHERE e.org_id = $1 AND e.id = $2 AND e.rule_code = 'PAYROLL_RUN_SOLE_HOLDER' \
                   AND e.subject_type = 'PAYROLL_RUN' AND e.fallback_kind = 'SOLE_HOLDER' \
                   AND e.consumed_at IS NOT NULL FOR UPDATE OF e"
            ))
            .bind(org.as_uuid())
            .bind(exception)
            .fetch_optional(tx.as_mut())
            .await
            .map_err(|_| KernelError::internal("payroll review unavailable"))?;
            // A caller with no say over the step learns nothing of whether a review exists.
            let Some((run, step, requester, submitter, role_key)) = record else {
                return Err(super::document::missing().into());
            };
            if !may_review(tx, org, *actor.as_uuid(), (run, &role_key)).await? {
                return Err(super::document::missing().into());
            }
            match bar(tx, *actor.as_uuid(), (step, requester, submitter)).await {
                Some(Bar::NoSay) => return Err(super::document::missing().into()),
                Some(Bar::Approver) => {
                    return Err(KernelError::forbidden("another payroll approver must review this approval")
                        .with_code("approvals.refuse.sole_holder_review_own")
                        .into());
                }
                Some(Bar::Unbound) => {
                    return Err(KernelError::forbidden(
                        "the reviewer's account must be linked to its person to review an approval",
                    )
                    .with_code("payroll.refuse.identity_unbound")
                    .into());
                }
                Some(Bar::PartyUnbound) => {
                    return Err(KernelError::forbidden(
                        "the approver's and submitter's accounts must be linked to their persons to review an approval",
                    )
                    .with_code("approvals.refuse.sole_holder_review_unbound")
                    .into());
                }
                None => {}
            }
            let done = json!({"id": exception, "status": "REVIEWED"});
            let reviewed: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM audit_events WHERE org_id = $1 AND target_type = 'governed_exception' \
                   AND target_id = $2 AND action = 'exception.review')",
            )
            .bind(org.as_uuid())
            .bind(exception.to_string())
            .fetch_one(tx.as_mut())
            .await
            .map_err(|_| KernelError::internal("payroll review unavailable"))?;
            // Done already: a retry needs no second passkey ceremony.
            if reviewed {
                return Ok((done, Vec::new()));
            }
            let envelope = body.step_up.ok_or(ReviewError::Http(
                StatusCode::PRECONDITION_REQUIRED,
                "passkey_step_up_required",
                "reviewing a sole-holder approval requires a passkey step-up bound to it",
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
            let event = AuditEvent::new(Some(actor), AuditAction::new("exception.review")?, "governed_exception",
                exception.to_string(), TraceContext::generate(), OffsetDateTime::now_utc())
                .with_org(org)
                .with_snapshots(None, Some(json!({"runId": run, "acknowledged": true, "stepUpAssertionId": assertion})));
            Ok((done, vec![event]))
        })
    })
    .await?;
    Ok(Json(response))
}
