// SPDX-License-Identifier: LicenseRef-Proprietary
//! A salary account its only Bank holder confirmed alone is reviewed, with a passkey step-up, by
//! a holder of the grant the confirmation needs (Bank edit at the person's place) once one exists,
//! as a person other than the one who confirmed it.
use super::sole_holder_review::{ReviewError, record, refuse_dependent, unreviewed};
use super::*;
use console_action_inbox_application::{ActionInboxLink, ActionInboxSourceItem};
use console_hr_adapter_postgres::bank_account::{bank_edited_in_tx, bank_editor_in_tx};
use console_kernel_core::OrgId;
use console_platform_auth::MobilePasskeyStepUpEnvelope;
use console_platform_authz::cedar_pbac::actions::independent_people::refusal_in_tx;
use serde_json::json;
use sqlx::{Postgres, Transaction};

type Tx<'a> = Transaction<'a, Postgres>;

/// Whether `actor` may review a confirmation of `employee`'s account: Bank edit there.
async fn may_review(
    tx: &mut Tx<'_>,
    org: OrgId,
    actor: Uuid,
    employee: Uuid,
) -> Result<bool, KernelError> {
    bank_editor_in_tx(tx, org, actor, employee)
        .await
        .map_err(|_| KernelError::internal("bank reviewers unavailable"))
}

/// The confirmations `principal` may review, consumed by `as_of`.
pub(super) async fn items(
    tx: &mut Tx<'_>,
    principal: &Principal,
    as_of: OffsetDateTime,
) -> Result<Vec<ActionInboxSourceItem>, KernelError> {
    type Row = (
        Uuid,
        Uuid,
        Uuid,
        Option<OffsetDateTime>,
        OffsetDateTime,
        String,
        String,
    );
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "SELECT e.id, e.subject_id, e.requested_by, e.review_due_at, e.consumed_at, \
                COALESCE(u.display_name, ''), COALESCE(p.name, '') \
         FROM governed_exceptions e \
         LEFT JOIN person_employees_current p ON p.org_id = e.org_id AND p.id = e.subject_id \
         LEFT JOIN person_accounts_current u ON u.org_id = e.org_id AND u.id = e.requested_by \
         WHERE e.org_id = $1 AND e.consumed_at <= $2 AND ",
        unreviewed!("BANK_ACCOUNT_SOLE_HOLDER", "EMPLOYEE"),
        " ORDER BY e.consumed_at, e.id"
    ))
    .bind(principal.org_id.as_uuid())
    .bind(as_of)
    .fetch_all(tx.as_mut())
    .await
    .map_err(|_| KernelError::internal("bank account reviews unavailable"))?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let (org, actor) = (principal.org_id, *principal.user_id.as_uuid());
    // Whoever confirmed never reviews it, on any of their accounts, nor does an unlinked account.
    let mut independent = Vec::with_capacity(rows.len());
    for row in rows {
        if refusal_in_tx(tx.as_mut(), Some(row.2), actor)
            .await
            .is_none()
        {
            independent.push(row);
        }
    }
    let rows = independent;
    let employees: Vec<Uuid> = rows.iter().map(|row| row.1).collect();
    // One load of the viewer's grants for every confirmation, not one per row.
    let edited = bank_edited_in_tx(tx, org, actor, &employees)
        .await
        .map_err(|_| KernelError::internal("bank reviewers unavailable"))?;
    let mut items = Vec::new();
    for (id, employee, _, due, consumed, who, name) in rows {
        if !edited.contains(&employee) {
            continue;
        }
        items.push(ActionInboxSourceItem {
            due_basis: None,
            id: format!("sole_holder_review:{id}"),
            kind: "bank_account_sole_holder_review".into(),
            ref_code: String::new(),
            title: name,
            site: None,
            who: Some(who),
            due,
            submitted: Some(consumed),
            created_at: consumed,
            // The row opens the person; the review names the confirmation by its own link.
            links: vec![
                ActionInboxLink {
                    kind: "employee".into(),
                    id: employee.to_string(),
                    label: None,
                },
                ActionInboxLink {
                    kind: "bank_account_confirm".into(),
                    id: id.to_string(),
                    label: None,
                },
            ],
            context: None,
        });
    }
    Ok(items)
}

// console-gate: state-changing-handler
/// Records the review of the confirmation recorded on exception `raw`, once, with the reviewer's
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
                let found: Option<(Uuid, Uuid)> = sqlx::query_as(
                    "SELECT e.subject_id, e.requested_by FROM governed_exceptions e \
                 WHERE e.org_id = $1 AND e.id = $2 AND e.rule_code = 'BANK_ACCOUNT_SOLE_HOLDER' \
                   AND e.subject_type = 'EMPLOYEE' AND e.fallback_kind = 'SOLE_HOLDER' \
                   AND e.consumed_at IS NOT NULL FOR UPDATE OF e",
                )
                .bind(org.as_uuid())
                .bind(exception)
                .fetch_optional(tx.as_mut())
                .await
                .map_err(|_| KernelError::internal("bank account review unavailable"))?;
                // A caller with no say hears the same as for no such confirmation.
                let Some((employee, requester)) = found else {
                    return Err(super::document::missing().into());
                };
                if !may_review(tx, org, *actor.as_uuid(), employee).await? {
                    return Err(super::document::missing().into());
                }
                let own =
                    KernelError::forbidden("another Bank holder must review this confirmation")
                        .with_code("approvals.refuse.bank_sole_holder_review_own");
                let unbound = KernelError::forbidden(
                    "the reviewer's account must be linked to its person to review a confirmation",
                )
                .with_code("approvals.refuse.identity_unbound");
                refuse_dependent(tx, (requester, *actor.as_uuid()), (own, unbound)).await?;
                let snapshot = json!({"employeeId": employee, "acknowledged": true});
                record(tx, (passkeys, step_up), (org, actor), exception, snapshot).await
            })
        })
        .await?;
    Ok(Json(response))
}
