// SPDX-License-Identifier: LicenseRef-Proprietary
//! Leave its only decider approved for themselves is reviewed, with a passkey step-up, by anybody
//! else who can decide leave there once one exists.
use super::sole_holder_review::{ReviewError, record, refuse_dependent, unreviewed};
use super::*;
use console_action_inbox_application::{ActionInboxLink, ActionInboxSourceItem};
use console_leave_adapter_postgres::decisions::DecisionScope;
use console_platform_auth::MobilePasskeyStepUpEnvelope;
use console_platform_authz::cedar_pbac::actions::independent_people::refusal_in_tx;
use serde_json::json;
use sqlx::{Postgres, QueryBuilder, Transaction};

type Tx<'a> = Transaction<'a, Postgres>;

#[derive(sqlx::FromRow)]
struct Approved {
    id: Uuid,
    request: Uuid,
    requested_by: Uuid,
    due: Option<OffsetDateTime>,
    consumed: OffsetDateTime,
    who: String,
    name: String,
}

/// The unreviewed approvals of leave `p` could decide, or the one named, reviewed or not.
async fn approved(
    tx: &mut Tx<'_>,
    p: &Principal,
    exception: Option<Uuid>,
) -> Result<Vec<Approved>, KernelError> {
    let failed = || KernelError::internal("leave reviews unavailable");
    if exception.is_none() {
        let waiting: bool = sqlx::query_scalar(concat!(
            "SELECT EXISTS (SELECT 1 FROM governed_exceptions e WHERE ",
            unreviewed!("LEAVE_SOLE_HOLDER", "LEAVE_REQUEST"),
            ")"
        ))
        .fetch_one(tx.as_mut())
        .await
        .map_err(|_| failed())?;
        if !waiting {
            return Ok(Vec::new());
        }
    }
    let scope = DecisionScope::load(tx, p.org_id, p.user_id)
        .await
        .map_err(|_| failed())?;
    let mut query = QueryBuilder::new(
        "SELECT x.id, lr.id AS request, x.requested_by, x.review_due_at AS due, \
                x.consumed_at AS consumed, COALESCE(u.display_name, '') AS who, e.name \
         FROM governed_exceptions x \
         JOIN leave_requests lr ON lr.org_id = x.org_id AND lr.sole_holder_exception_id = x.id \
         JOIN person_employees_current e ON e.org_id = lr.org_id AND e.id = lr.subject_employee_id \
         LEFT JOIN employment_resolved_assignments ea ON ea.org_id = e.org_id AND ea.employee_id = e.id \
         LEFT JOIN person_accounts_current u ON u.org_id = x.org_id AND u.id = x.requested_by \
         WHERE x.org_id = ",
    );
    query.push_bind(*p.org_id.as_uuid());
    if let Some(id) = exception {
        query.push(" AND x.id = ").push_bind(id);
    } else {
        query.push(concat!(
            " AND x.id IN (SELECT e.id FROM governed_exceptions e WHERE ",
            unreviewed!("LEAVE_SOLE_HOLDER", "LEAVE_REQUEST"),
            ")"
        ));
    }
    query.push(" AND ");
    scope.push(&mut query, "lr.branch_id");
    query.push(" ORDER BY x.consumed_at, x.id");
    query
        .build_query_as()
        .fetch_all(tx.as_mut())
        .await
        .map_err(|_| failed())
}

/// The approvals `principal` may review, consumed by `as_of`.
pub(super) async fn items(
    tx: &mut Tx<'_>,
    principal: &Principal,
    as_of: OffsetDateTime,
) -> Result<Vec<ActionInboxSourceItem>, KernelError> {
    let actor = *principal.user_id.as_uuid();
    let mut items = Vec::new();
    for row in approved(tx, principal, None).await? {
        // Whoever approved never reviews it, on any of their accounts, nor does an unlinked account.
        if row.consumed > as_of
            || refusal_in_tx(tx.as_mut(), Some(row.requested_by), actor)
                .await
                .is_some()
        {
            continue;
        }
        let link = |kind: &str, id: String| ActionInboxLink {
            kind: kind.into(),
            id,
            label: None,
        };
        items.push(ActionInboxSourceItem {
            due_basis: None,
            id: format!("sole_holder_review:{}", row.id),
            kind: "leave_sole_holder_review".into(),
            ref_code: String::new(),
            title: row.name,
            site: None,
            who: Some(row.who),
            due: row.due,
            submitted: Some(row.consumed),
            created_at: row.consumed,
            // The row opens the leave; the review names the approval by its own link.
            links: vec![
                link("approval_run", format!("{}{}", leave::PREFIX, row.request)),
                link("leave_sole_holder", row.id.to_string()),
            ],
            context: None,
        });
    }
    Ok(items)
}

// console-gate: state-changing-handler
/// Records the review of the approval recorded on exception `raw`, once, with the reviewer's
/// passkey step-up bound to it.
pub(super) async fn acknowledge(
    state: &Approvals,
    principal: Principal,
    raw: &str,
    step_up: Option<MobilePasskeyStepUpEnvelope>,
) -> Result<Json<Value>, ReviewError> {
    let exception = Uuid::parse_str(raw).map_err(|_| super::document::missing())?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let passkeys = state.passkey_step_up.clone();
    let response =
        console_platform_db::with_audits::<_, _, ReviewError>(&state.pool, org, move |tx| {
            Box::pin(async move {
                // One review at a time.
                sqlx::query(
                    "SELECT 1 FROM governed_exceptions WHERE org_id = $1 AND id = $2 FOR UPDATE",
                )
                .bind(org.as_uuid())
                .bind(exception)
                .execute(tx.as_mut())
                .await
                .map_err(|_| KernelError::internal("leave reviews unavailable"))?;
                // A caller with no say hears the same as for no such approval.
                let Some(row) = approved(tx, &principal, Some(exception)).await?.pop() else {
                    return Err(super::document::missing().into());
                };
                let own =
                    KernelError::forbidden("another leave approver must review this approval")
                        .with_code("approvals.refuse.leave_sole_holder_review_own");
                let unbound = KernelError::forbidden(
                    "the reviewer's account must be linked to its person to review an approval",
                )
                .with_code("approvals.refuse.identity_unbound");
                refuse_dependent(tx, (row.requested_by, *actor.as_uuid()), (own, unbound)).await?;
                let snapshot = json!({"leaveRequestId": row.request, "acknowledged": true});
                record(tx, (passkeys, step_up), (org, actor), exception, snapshot).await
            })
        })
        .await?;
    Ok(Json(response))
}
