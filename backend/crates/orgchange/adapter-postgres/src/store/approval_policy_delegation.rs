// SPDX-License-Identifier: LicenseRef-Proprietary
//! Active delegation lookup and delegator separation-of-duties checks for org-change steps.
use crate::*;

/// Lists active delegators who have granted `actor` substitute approval authority
/// for `org_structure` today (KST, as delegations are entered) when tenant policy
/// permits delegation. A deactivated delegator delegates nothing.
pub(crate) async fn active_delegators_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
) -> Result<Vec<Uuid>, PgOrgChangeError> {
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT d.delegator_user_id FROM approval_delegations d \
         JOIN users u ON u.id = d.delegator_user_id AND u.org_id = d.org_id AND u.is_active \
         WHERE d.org_id = $1 AND d.delegate_user_id = $2 \
           AND d.valid_from <= $3 AND d.valid_to >= $3 \
           AND d.revoked_at IS NULL \
           AND (d.doc_classes IS NULL OR 'org_structure' = ANY(d.doc_classes)) \
           AND COALESCE((SELECT p.allow_delegation FROM approval_policies p \
                         WHERE p.org_id = $1 AND p.doc_class = 'org_structure' AND p.active = true \
                         ORDER BY p.version DESC LIMIT 1), true) \
         ORDER BY d.created_at DESC",
    )
    .bind(*org.as_uuid())
    .bind(*actor.as_uuid())
    .bind(today_kst())
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows)
}

/// The first active delegator of `actor` who can approve.
pub(crate) async fn delegated_approver_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
) -> Result<Option<Uuid>, PgOrgChangeError> {
    // This capability only admits the caller to the decision transaction.
    // The locked request is checked against a single delegator there.
    for user in active_delegators_in_tx(tx, org, actor).await? {
        if let Ok(facts) =
            console_platform_authz::cedar_pbac::visible::load_facts(tx, org, user).await
            && facts
                .permitted_nodes("org_change_approve")
                .is_ok_and(|nodes| !nodes.is_empty())
        {
            return Ok(Some(user));
        }
    }
    Ok(None)
}

/// Whether two accounts are the same account or bound to the same person.
pub(crate) async fn same_person_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    a: Uuid,
    b: Uuid,
) -> Result<bool, PgOrgChangeError> {
    Ok(sqlx::query_scalar(
        "SELECT ($2 = $3) OR COALESCE(d.maker_person IS NOT NULL AND d.maker_person = d.checker_person, false) \
         FROM public.console_decision_people($1, $2, $3) d",
    )
    .bind(*org.as_uuid())
    .bind(a)
    .bind(b)
    .fetch_one(tx.as_mut())
    .await?)
}

pub(crate) async fn delegator_violates_sod_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    request_id: Uuid,
    latest_round: i16,
    drafted_by: Uuid,
    delegator_id: Uuid,
) -> Result<Option<&'static str>, PgOrgChangeError> {
    if same_person_in_tx(tx, org, drafted_by, delegator_id).await? {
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

impl PgOrgChangeStore {
    pub async fn has_active_org_change_delegation(
        &self,
        actor: UserId,
    ) -> Result<bool, PgOrgChangeError> {
        let org = current_org().map_err(KernelError::from)?;
        with_org_conn(&self.pool, org, move |tx| {
            Box::pin(async move { Ok(delegated_approver_in_tx(tx, org, actor).await?.is_some()) })
        })
        .await
    }
}
