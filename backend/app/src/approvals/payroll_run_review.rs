// SPDX-License-Identifier: LicenseRef-Proprietary
//! The review a payroll approval step decided by its only holder is due: an inbox item, by the
//! step's exception, for everyone else who could decide that step, until one of them records
//! it with a passkey step-up. The approver never clears it, nor does an account not linked to
//! its person: it waits for a second person.
use super::sole_holder_review::{ReviewError, record, refuse_dependent};
use super::*;
use console_action_inbox_application::{ActionInboxLink, ActionInboxSourceItem};
use console_kernel_core::OrgId;
use console_payroll_adapter_postgres::approval_steps::decides_step_in_tx;
use console_platform_authz::cedar_pbac::actions::independent_people::refusal_in_tx;
use serde_json::json;
use sqlx::{Postgres, Transaction};

type Tx<'a> = Transaction<'a, Postgres>;

/// A spent payroll sole-holder exception nobody has reviewed yet.
macro_rules! unreviewed {
    () => {
        "e.rule_code='PAYROLL_RUN_SOLE_HOLDER' AND e.subject_type='PAYROLL_RUN' AND e.fallback_kind='SOLE_HOLDER' \
         AND e.consumed_at IS NOT NULL AND NOT EXISTS (SELECT 1 FROM audit_events a WHERE a.org_id=e.org_id \
           AND a.target_type='governed_exception' AND a.target_id=e.id::text AND a.action='exception.review')"
    };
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
        String,
        Option<OffsetDateTime>,
        OffsetDateTime,
        String,
        String,
    );
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "SELECT e.id, e.subject_id, e.requested_by, s.role_key, e.review_due_at, e.consumed_at, \
                COALESCE(u.display_name, ''), r.source_label \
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
    for (id, run, requester, role_key, due, consumed, name, label) in rows {
        if refusal_in_tx(tx.as_mut(), Some(requester), actor)
            .await
            .is_some()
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
            let found: Option<(Uuid, Uuid, String)> = sqlx::query_as(
                "SELECT e.subject_id, e.requested_by, s.role_key FROM governed_exceptions e \
                 JOIN payroll_run_approval_steps s ON s.org_id = e.org_id AND s.sole_holder_exception_id = e.id \
                 WHERE e.org_id = $1 AND e.id = $2 AND e.rule_code = 'PAYROLL_RUN_SOLE_HOLDER' \
                   AND e.subject_type = 'PAYROLL_RUN' AND e.fallback_kind = 'SOLE_HOLDER' \
                   AND e.consumed_at IS NOT NULL FOR UPDATE OF e",
            )
            .bind(org.as_uuid())
            .bind(exception)
            .fetch_optional(tx.as_mut())
            .await
            .map_err(|_| KernelError::internal("payroll review unavailable"))?;
            // A caller with no say over the step learns nothing of whether a review exists.
            let Some((run, requester, role_key)) = found else {
                return Err(super::document::missing().into());
            };
            if !may_review(tx, org, *actor.as_uuid(), (run, &role_key)).await? {
                return Err(super::document::missing().into());
            }
            let own = KernelError::forbidden("another payroll approver must review this approval")
                .with_code("approvals.refuse.sole_holder_review_own");
            let unbound = KernelError::forbidden(
                "the reviewer's account must be linked to its person to review an approval",
            )
            .with_code("payroll.refuse.identity_unbound");
            refuse_dependent(tx, (requester, *actor.as_uuid()), (own, unbound)).await?;
            let snapshot = json!({"runId": run, "acknowledged": true});
            record(tx, (passkeys, body.step_up), (org, actor), exception, snapshot).await
        })
    })
    .await?;
    Ok(Json(response))
}
