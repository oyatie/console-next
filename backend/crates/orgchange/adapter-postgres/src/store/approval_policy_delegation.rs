// SPDX-License-Identifier: LicenseRef-Proprietary
//! Active delegation lookup and delegator separation-of-duties checks for org-change steps.
use crate::*;
use console_platform_authz::{
    access::{NodeKind, NodeRef},
    cedar_pbac::visible::load_facts,
};

/// Lists active delegators who have granted `actor` substitute approval authority
/// for `org_structure` today when tenant policy permits delegation.
pub(super) async fn active_delegators_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
) -> Result<Vec<Uuid>, PgOrgChangeError> {
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT d.delegator_user_id FROM approval_delegations d \
         WHERE d.org_id = $1 AND d.delegate_user_id = $2 \
           AND d.valid_from <= CURRENT_DATE AND d.valid_to >= CURRENT_DATE \
           AND d.revoked_at IS NULL \
           AND (d.doc_classes IS NULL OR 'org_structure' = ANY(d.doc_classes)) \
           AND COALESCE((SELECT p.allow_delegation FROM approval_policies p \
                         WHERE p.org_id = $1 AND p.doc_class = 'org_structure' AND p.active = true \
                         ORDER BY p.version DESC LIMIT 1), true) \
         ORDER BY d.created_at DESC",
    )
    .bind(*org.as_uuid())
    .bind(*actor.as_uuid())
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows)
}

/// Finds the first active delegator of `actor` who holds `org_change_approve`.
pub(crate) async fn delegated_approver_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
) -> Result<Option<Uuid>, PgOrgChangeError> {
    let delegators = active_delegators_in_tx(tx, org, actor).await?;
    if delegators.is_empty() {
        return Ok(None);
    }
    let node = NodeRef {
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    };
    for delegator in delegators {
        let access = load_facts(tx, org, delegator).await?;
        if access
            .authorize("org_change_approve", node)
            .unwrap_or(false)
        {
            return Ok(Some(delegator));
        }
    }
    Ok(None)
}

async fn delegator_violates_sod_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    request_id: Uuid,
    latest_round: i16,
    drafted_by: Uuid,
    delegator_id: Uuid,
) -> Result<Option<&'static str>, PgOrgChangeError> {
    let is_drafter: bool = sqlx::query_scalar(
        "SELECT ($2 = $3) OR COALESCE(d.maker_person IS NOT NULL AND d.maker_person = d.checker_person, false) \
         FROM public.console_decision_people($1, $2, $3) d",
    )
    .bind(*org.as_uuid())
    .bind(drafted_by)
    .bind(delegator_id)
    .fetch_one(tx.as_mut())
    .await?;
    if is_drafter {
        return Ok(Some("delegator drafted this request"));
    }
    let already_decided: bool = sqlx::query_scalar(
        "SELECT EXISTS( \
           SELECT 1 FROM org_change_approval_steps s \
           CROSS JOIN LATERAL public.console_decision_people($1, s.decided_by, $4) h \
           LEFT JOIN LATERAL public.console_decision_people($1, s.acted_as_delegate_for, $4) hd \
             ON s.acted_as_delegate_for IS NOT NULL \
           WHERE s.org_id = $1 AND s.request_id = $2 AND s.round = $3 AND s.decision <> 'PENDING' \
             AND (s.decided_by = $4 OR s.acted_as_delegate_for = $4 \
                  OR (h.maker_person IS NOT NULL AND h.maker_person = h.checker_person) \
                  OR (hd.maker_person IS NOT NULL AND hd.maker_person = hd.checker_person)) \
         )",
    )
    .bind(*org.as_uuid())
    .bind(request_id)
    .bind(latest_round)
    .bind(delegator_id)
    .fetch_one(tx.as_mut())
    .await?;
    if already_decided {
        return Ok(Some("delegator already decided a step on this request"));
    }
    Ok(None)
}

/// Resolves `acted_as_delegate_for` for a step decision, honoring co-head
/// `eligible_user_ids` and refusing delegation when the delegator violates SoD.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn resolve_step_delegator_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    request_id: Uuid,
    latest_round: i16,
    drafted_by: Uuid,
    assigned_user_id: Option<Uuid>,
    eligible_user_ids: Option<&[Uuid]>,
) -> Result<Option<Uuid>, PgOrgChangeError> {
    let holders: Vec<Uuid> = match eligible_user_ids {
        Some(ids) if !ids.is_empty() => ids.to_vec(),
        _ => assigned_user_id.into_iter().collect(),
    };
    if !holders.is_empty() {
        if holders.contains(actor.as_uuid()) {
            return Ok(None);
        }
        let delegators = active_delegators_in_tx(tx, org, actor).await?;
        let mut sod_violation: Option<&'static str> = None;
        for delegator in delegators.into_iter().filter(|d| holders.contains(d)) {
            if let Some(reason) = delegator_violates_sod_in_tx(
                tx,
                org,
                request_id,
                latest_round,
                drafted_by,
                delegator,
            )
            .await?
            {
                sod_violation.get_or_insert(reason);
                continue;
            }
            return Ok(Some(delegator));
        }
        if let Some(reason) = sod_violation {
            return Err(KernelError::conflict(reason)
                .with_code("approval_delegation_sod_violation")
                .into());
        }
        return Err(KernelError::forbidden(
            "approval step is assigned to another approver without active delegation",
        )
        .with_code("org_change.refuse.missing_grant")
        .into());
    }
    let node = NodeRef {
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    };
    let access = load_facts(tx, org, *actor.as_uuid()).await?;
    if access
        .authorize("org_change_approve", node)
        .unwrap_or(false)
    {
        return Ok(None);
    }
    let delegators = active_delegators_in_tx(tx, org, actor).await?;
    let mut sod_violation: Option<&'static str> = None;
    for delegator in delegators {
        let delegator_access = load_facts(tx, org, delegator).await?;
        if !delegator_access
            .authorize("org_change_approve", node)
            .unwrap_or(false)
        {
            continue;
        }
        if let Some(reason) =
            delegator_violates_sod_in_tx(tx, org, request_id, latest_round, drafted_by, delegator)
                .await?
        {
            sod_violation.get_or_insert(reason);
            continue;
        }
        return Ok(Some(delegator));
    }
    if let Some(reason) = sod_violation {
        return Err(KernelError::conflict(reason)
            .with_code("approval_delegation_sod_violation")
            .into());
    }
    Ok(None)
}
