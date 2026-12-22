// SPDX-License-Identifier: LicenseRef-Proprietary
//! A salary account its only Bank holder confirmed alone is reviewed by a Bank edit holder at the
//! person's place once one exists, other than the person who confirmed it.
use super::sole_holder_review::{ReviewError, is_approver, review_events, reviewed, unreviewed};
use super::*;
use console_action_inbox_application::{ActionInboxLink, ActionInboxSourceItem};
use console_hr_adapter_postgres::bank_account::bank_editor_in_tx;
use console_kernel_core::OrgId;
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
        Option<Uuid>,
        Option<OffsetDateTime>,
        OffsetDateTime,
        String,
        String,
    );
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "SELECT e.id, e.subject_id, e.requested_by, u.person_id, e.review_due_at, e.consumed_at, \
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
    let actor = *principal.user_id.as_uuid();
    let mut items = Vec::new();
    for (id, employee, requester, person, due, consumed, who, name) in rows {
        if is_approver(tx, principal.org_id, actor, (requester, person)).await?
            || !may_review(tx, principal.org_id, actor, employee).await?
        {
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
/// Records the review of the confirmation recorded on exception `raw`, once.
pub(super) async fn acknowledge(
    pool: &sqlx::PgPool,
    principal: Principal,
    raw: &str,
) -> Result<Json<Value>, InboxError> {
    let exception = Uuid::parse_str(raw).map_err(|_| super::document::missing())?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let response = console_platform_db::with_audits::<_, _, ReviewError>(pool, org, move |tx| {
        Box::pin(async move {
            let record: Option<(Uuid, Uuid, Option<Uuid>)> = sqlx::query_as(
                "SELECT e.subject_id, e.requested_by, u.person_id FROM governed_exceptions e \
                 JOIN users u ON u.org_id = e.org_id AND u.id = e.requested_by \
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
            let Some((employee, requester, person)) = record else {
                return Err(super::document::missing().into());
            };
            if !may_review(tx, org, *actor.as_uuid(), employee).await? {
                return Err(super::document::missing().into());
            }
            if is_approver(tx, org, *actor.as_uuid(), (requester, person)).await? {
                return Err(KernelError::forbidden(
                    "another Bank holder must review this confirmation",
                )
                .with_code("approvals.refuse.bank_sole_holder_review_own")
                .into());
            }
            let snapshot = json!({"employeeId": employee, "acknowledged": true});
            let events = review_events(tx, (org, actor), exception, snapshot).await?;
            Ok((reviewed(exception), events))
        })
    })
    .await
    .map_err(|e| InboxError::from(KernelError::from(e)))?;
    Ok(Json(response))
}
