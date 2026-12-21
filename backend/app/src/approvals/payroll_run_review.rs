// SPDX-License-Identifier: LicenseRef-Proprietary
//! The review a payroll run approved by its only approver is due: an inbox item for everyone
//! else who could decide the run, until one of them records it. The approver never clears it,
//! alone or not: it waits for a second person.
use super::*;
use console_action_inbox_application::{ActionInboxLink, ActionInboxSourceItem};
use console_kernel_core::{AuditAction, AuditEvent, OrgId, TraceContext};
use console_platform_authz::cedar_pbac::actions::period_unlock_review::Reviewers;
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
                tracing::error!(%error, "payroll review failed");
                KernelError::internal("payroll review unavailable")
            }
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

/// Whether `actor` is the approver: their account, or another account of the same person.
async fn is_approver(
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
            .map_err(|_| KernelError::internal("payroll reviewers unavailable"))?
            .flatten();
    Ok(person.is_some() && mine == person)
}

/// Those who could decide `run` now, each with their natural person.
async fn reviewers(tx: &mut Tx<'_>, org: OrgId, run: Uuid) -> Result<Reviewers, KernelError> {
    let deciders = console_payroll_adapter_postgres::approval_steps::run_deciders_in_tx(
        tx,
        *org.as_uuid(),
        run,
    )
    .await
    .map_err(|e| e.into_kernel_error())?;
    let people: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT id, COALESCE(person_id, id) FROM users WHERE org_id = $1 AND id = ANY($2)",
    )
    .bind(org.as_uuid())
    .bind(deciders)
    .fetch_all(tx.as_mut())
    .await
    .map_err(|_| KernelError::internal("payroll reviewers unavailable"))?;
    Ok(Reviewers::new(org, people.into_iter().collect()))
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
        Option<Uuid>,
        Option<OffsetDateTime>,
        OffsetDateTime,
        String,
        String,
    );
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "SELECT e.id, e.subject_id, e.requested_by, u.person_id, e.review_due_at, e.consumed_at, \
                COALESCE(u.display_name, ''), r.source_label \
         FROM governed_exceptions e \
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
    let mut items = Vec::new();
    for (id, run, requester, person, due, consumed, name, label) in rows {
        let actor = *principal.user_id.as_uuid();
        if is_approver(tx, principal.org_id, actor, (requester, person)).await?
            || !reviewers(tx, principal.org_id, run)
                .await?
                .allows(actor, requester, person)?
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
/// Records the review of the run's sole-holder exception, once; a repeat changes nothing.
pub(super) async fn acknowledge(
    State(state): State<Approvals>,
    Extension(principal): Extension<Principal>,
    Path(key): Path<String>,
) -> Result<Json<Value>, InboxError> {
    let Some(run) = key
        .strip_prefix("payroll_run:")
        .and_then(|raw| Uuid::parse_str(raw).ok())
    else {
        return Err(super::document::missing().into());
    };
    let (org, actor) = (principal.org_id, principal.user_id);
    let response = console_platform_db::with_audits::<_, _, ReviewError>(&state.pool, org, move |tx| {
        Box::pin(async move {
            let record: Option<(Uuid, Uuid, Option<Uuid>)> = sqlx::query_as(
                "SELECT e.id, e.requested_by, u.person_id FROM payroll_draft_runs r \
                 JOIN governed_exceptions e ON e.org_id = r.org_id AND e.id = r.sole_holder_exception_id \
                 JOIN users u ON u.org_id = e.org_id AND u.id = e.requested_by \
                 WHERE r.org_id = $1 AND r.id = $2 AND e.consumed_at IS NOT NULL FOR UPDATE OF e"
            )
            .bind(org.as_uuid())
            .bind(run)
            .fetch_optional(tx.as_mut())
            .await
            .map_err(|_| KernelError::internal("payroll review unavailable"))?;
            let reviewers = reviewers(tx, org, run).await?;
            // Refuse a caller with no say before telling them whether a review exists.
            let Some((exception, requester, person)) =
                record.filter(|_| reviewers.allows(*actor.as_uuid(), Uuid::nil(), None).unwrap_or(false))
            else {
                return Err(super::document::missing().into());
            };
            if is_approver(tx, org, *actor.as_uuid(), (requester, person)).await?
                || !reviewers.allows(*actor.as_uuid(), requester, person)?
            {
                return Err(KernelError::forbidden("another payroll approver must review this approval")
                    .with_code("approvals.refuse.sole_holder_review_own")
                    .into());
            }
            let reviewed: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM audit_events WHERE org_id = $1 AND target_type = 'governed_exception' \
                   AND target_id = $2 AND action = 'exception.review')",
            )
            .bind(org.as_uuid())
            .bind(exception.to_string())
            .fetch_one(tx.as_mut())
            .await
            .map_err(|_| KernelError::internal("payroll review unavailable"))?;
            let events = if reviewed {
                Vec::new()
            } else {
                vec![AuditEvent::new(Some(actor), AuditAction::new("exception.review")?, "governed_exception",
                    exception.to_string(), TraceContext::generate(), OffsetDateTime::now_utc())
                    .with_org(org)
                    .with_snapshots(None, Some(json!({"runId": run, "acknowledged": true})))]
            };
            Ok((json!({"id": exception, "status": "REVIEWED"}), events))
        })
    })
    .await
    .map_err(|e| InboxError::from(KernelError::from(e)))?;
    Ok(Json(response))
}
