// SPDX-License-Identifier: LicenseRef-Proprietary
//! One admission snapshot for the decision transaction and inbox approval membership.
use crate::*;
use console_platform_authz::{
    access::{NodeKind, NodeRef},
    cedar_pbac::{
        actions::org_change_step_decide::Facts,
        visible::{DecisionFacts, load_facts},
    },
};

#[derive(Clone)]
pub enum StepDecisionScope {
    Request(Uuid),
    Requests(Vec<Uuid>),
    OpenQueue,
    Submitted,
}

pub struct StepDecisionFacts {
    pub id: Uuid,
    pub decision: Facts,
    pub requester: bool,
    pub participant: bool,
    pub completed: bool,
    pub read: bool,
    pub delegated: bool,
}

impl StepDecisionFacts {
    /// Receiving work does not confer permission to decide it before identity verification.
    pub fn approval_list_facts(
        &self,
    ) -> console_platform_authz::cedar_pbac::actions::approval_document_list::Facts {
        console_platform_authz::cedar_pbac::actions::approval_document_list::Facts {
            read: self.read,
            requester: self.requester,
            participant: if self.completed {
                self.participant
            } else {
                self.decision.actor_decided_prior_step
            },
            can_review: self.decision.holds_permission && !self.decision.actor_is_drafter,
            completed: self.completed,
        }
    }
}

/// A decision names its locked request; submitted documents must have an approval route.
/// The access snapshot is loaded once, and person facts are read in one batch.
///
/// # Errors
/// Database or Cedar fact-loading failures refuse the operation.
pub async fn step_decision_facts_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    scope: StepDecisionScope,
) -> Result<Vec<StepDecisionFacts>, PgOrgChangeError> {
    let access = load_facts(tx, org, *actor.as_uuid()).await?;
    step_decision_facts_with_access_in_tx(tx, org, actor, scope, &access).await
}

/// Keep record/person decisions live while sharing a read request's account facts.
pub async fn step_decision_facts_with_access_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    scope: StepDecisionScope,
    access: &DecisionFacts,
) -> Result<Vec<StepDecisionFacts>, PgOrgChangeError> {
    access.access_permissions(org, *actor.as_uuid())?;
    let node = NodeRef {
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    };
    let direct = access
        .authorize("org_change_approve", node)
        .map_err(|_| KernelError::forbidden("org approval facts unavailable"))?;
    let mut read = access
        .authorize("org_change_read", node)
        .map_err(|_| KernelError::forbidden("org read facts unavailable"))?;
    let mut authority = super::step_authority::Authority::new(org, actor);
    let delegated_any = !direct && !authority.delegators(tx).await?.is_empty();
    read |= delegated_any;
    let base = Facts {
        holds_permission: direct || delegated_any,
        identities_bound: false,
        actor_is_drafter: false,
        actor_decided_prior_step: false,
        merge_requested: false,
    };
    let (requests, submitted) = match scope {
        StepDecisionScope::Request(id) => (Some(vec![id]), false),
        StepDecisionScope::Requests(ids) => (Some(ids), false),
        StepDecisionScope::OpenQueue => (None, false),
        StepDecisionScope::Submitted => (None, true),
    };
    if !base.holds_permission && !submitted {
        return Ok(requests
            .unwrap_or_default()
            .into_iter()
            .map(|id| StepDecisionFacts {
                id,
                decision: base,
                requester: false,
                participant: false,
                completed: false,
                read,
                delegated: false,
            })
            .collect());
    }
    let rows: Vec<FactRow> = sqlx::query_as(
        "SELECT r.id, d.maker_person IS NOT NULL AND d.checker_person IS NOT NULL \
                AND coalesce(p.bound,true), \
                coalesce(d.maker_person=d.checker_person,false), coalesce(p.repeated,false), \
                coalesce(any_r.participant,false), \
                r.drafted_by=$2, r.status <> 'IN_APPROVAL', \
                cur.assigned_user_id, cur.eligible_user_ids, cur.required_grant \
         FROM org_change_requests r \
         CROSS JOIN LATERAL public.console_decision_people($1,r.drafted_by,$2) d \
         LEFT JOIN LATERAL ( \
           SELECT bool_and(h.maker_person IS NOT NULL AND h.checker_person IS NOT NULL) AS bound, \
                  bool_or(s.decided_by=$2 OR s.acted_as_delegate_for=$2 \
                          OR h.maker_person=h.checker_person \
                          OR (s.acted_as_delegate_for IS NOT NULL AND hd.maker_person=hd.checker_person)) AS repeated \
           FROM org_change_approval_steps s \
           CROSS JOIN LATERAL public.console_decision_people($1,s.decided_by,$2) h \
           LEFT JOIN LATERAL public.console_decision_people($1,s.acted_as_delegate_for,$2) hd \
             ON s.acted_as_delegate_for IS NOT NULL \
           WHERE s.org_id=$1 AND s.request_id=r.id AND s.decision <> 'PENDING' \
             AND s.round = (SELECT COALESCE(MAX(m.round), 1) FROM org_change_approval_steps m \
                            WHERE m.org_id=$1 AND m.request_id=r.id) \
         ) p ON true \
         LEFT JOIN LATERAL ( \
           SELECT bool_or(s.decided_by=$2 OR s.acted_as_delegate_for=$2 \
                          OR h.maker_person=h.checker_person \
                          OR (s.acted_as_delegate_for IS NOT NULL AND hd.maker_person=hd.checker_person)) AS participant \
           FROM org_change_approval_steps s \
           CROSS JOIN LATERAL public.console_decision_people($1,s.decided_by,$2) h \
           LEFT JOIN LATERAL public.console_decision_people($1,s.acted_as_delegate_for,$2) hd \
             ON s.acted_as_delegate_for IS NOT NULL \
           WHERE s.org_id=$1 AND s.request_id=r.id AND s.decision <> 'PENDING' \
         ) any_r ON true \
         LEFT JOIN LATERAL ( \
           SELECT c.assigned_user_id, c.eligible_user_ids, c.required_grant \
           FROM org_change_approval_steps c \
           WHERE c.org_id=$1 AND c.request_id=r.id AND c.decision='PENDING' \
             AND c.round = (SELECT COALESCE(MAX(m.round), 1) FROM org_change_approval_steps m \
                            WHERE m.org_id=$1 AND m.request_id=r.id) \
           ORDER BY c.step_order LIMIT 1 \
         ) cur ON r.status = 'IN_APPROVAL' \
         WHERE r.org_id=$1 AND (r.id=ANY($3::uuid[]) OR ($3 IS NULL AND NOT $4 AND r.status='IN_APPROVAL') \
           OR ($4 AND r.status NOT IN ('DRAFT','PRECHECKED') AND EXISTS \
             (SELECT 1 FROM org_change_approval_steps s WHERE s.org_id=r.org_id AND s.request_id=r.id)))",
    )
    .bind(org.as_uuid())
    .bind(actor.as_uuid())
    .bind(requests)
    .bind(submitted)
    .fetch_all(tx.as_mut())
    .await
    .map_err(|_| {
        KernelError::forbidden("org approval identities unavailable")
            .with_code("org_change.refuse.identity_unbound")
    })?;
    let mut facts = Vec::with_capacity(rows.len());
    for row in rows {
        // The pending step's deciders and grant decide who holds permission for it.
        let gate = super::step_authority::StepGate::new(row.7, row.8, row.9);
        let admitting = authority.admitting(tx, access, &gate).await?;
        facts.push(StepDecisionFacts {
            id: row.0,
            requester: row.5,
            participant: row.4,
            completed: row.6,
            read,
            delegated: !admitting.is_empty() && !admitting.contains(&None),
            decision: Facts {
                holds_permission: !admitting.is_empty(),
                identities_bound: row.1,
                actor_is_drafter: row.2,
                actor_decided_prior_step: row.3,
                ..base
            },
        });
    }
    Ok(facts)
}

type FactRow = (
    Uuid,
    bool,
    bool,
    bool,
    bool,
    bool,
    bool,
    Option<Uuid>,
    Option<Vec<Uuid>>,
    Option<String>,
);
