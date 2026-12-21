// SPDX-License-Identifier: LicenseRef-Proprietary
//! One admission snapshot for the decision transaction and inbox approval membership.
use crate::*;
use console_platform_authz::cedar_pbac::{
    actions::org_change_step_decide::Facts,
    visible::{DecisionFacts, load_facts},
};

#[derive(Clone)]
pub enum StepDecisionScope {
    Request(Uuid),
    Requests(Vec<Uuid>),
    OpenQueue,
    Submitted,
    /// One submitted request, as its approval document reads it.
    Document(Uuid),
}

pub struct StepDecisionFacts {
    pub id: Uuid,
    pub decision: Facts,
    pub requester: bool,
    pub participant: bool,
    pub completed: bool,
    pub read: bool,
    pub tenant_read: bool,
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

/// Whether `actor` reads org changes over the whole tenant, which alone discloses their
/// participants. A snapshot that does not load reads as no.
pub async fn reads_tenant_in_tx(tx: Tx<'_, '_>, org: OrgId, actor: UserId) -> bool {
    load_facts(tx, org, *actor.as_uuid())
        .await
        .is_ok_and(|facts| super::step_authority::reads_tenant(&facts, org))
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
    let tenant_read = super::step_authority::reads_tenant(access, org);
    let mut authority = super::step_authority::Authority::new(org, actor, access);
    let (requests, submitted) = match scope {
        StepDecisionScope::Request(id) => (Some(vec![id]), false),
        StepDecisionScope::Requests(ids) => (Some(ids), false),
        StepDecisionScope::OpenQueue => (None, false),
        StepDecisionScope::Submitted => (None, true),
        StepDecisionScope::Document(id) => (Some(vec![id]), true),
    };
    let rows: Vec<FactRow> = sqlx::query_as(
        "SELECT r.id, d.maker_person IS NOT NULL AND d.checker_person IS NOT NULL \
                AND coalesce(p.bound,true) AS bound, \
                coalesce(d.maker_person=d.checker_person,false) AS drafter, coalesce(p.repeated,false) AS repeated, \
                coalesce(any_r.participant,false) AS participant, \
                r.drafted_by=$2 AS requester, r.status <> 'IN_APPROVAL' AS completed, \
                cur.assigned_user_id, cur.eligible_user_ids, cur.required_grant, r.target_kind, r.target_ref, r.proposal \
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
         WHERE r.org_id=$1 AND ($3 IS NULL OR r.id=ANY($3::uuid[])) \
           AND CASE WHEN $4 THEN r.status NOT IN ('DRAFT','PRECHECKED') AND EXISTS \
               (SELECT 1 FROM org_change_approval_steps s WHERE s.org_id=r.org_id AND s.request_id=r.id) \
             ELSE $3 IS NOT NULL OR r.status='IN_APPROVAL' END",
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
        let parsed = TargetKind::from_db(&row.target_kind)
            .map_err(PgOrgChangeError::from)
            .and_then(|kind| Ok((kind, crate::rows::parse_proposal(&row.proposal)?)));
        let (kind, proposal) = match parsed {
            Ok(parsed) => parsed,
            Err(error) => {
                // One unreadable stored request is left out, never the whole page.
                tracing::warn!(request = %row.id, error = %error, "org change left out: it cannot be read");
                continue;
            }
        };
        // A unit named by label reaches no node, so only a tenant-wide holder keeps the request.
        let nodes =
            super::draft_admission::request_nodes(access, org, kind, &row.target_ref, &proposal)
                .unwrap_or_default();
        let gate = super::step_authority::StepGate::new(
            row.assigned_user_id,
            row.eligible_user_ids,
            row.required_grant,
        );
        let admitting = authority.admitting(tx, &nodes, &gate).await?;
        let delegated = !admitting.is_empty() && !admitting.contains(&None);
        facts.push(StepDecisionFacts {
            id: row.id,
            requester: row.requester,
            participant: row.participant,
            completed: row.completed,
            tenant_read,
            // Its drafter and those who decided it keep the record, whatever later
            // happens to the units it names.
            read: authority.reads(&nodes) || delegated || row.requester || row.participant,
            delegated,
            decision: Facts {
                holds_permission: !admitting.is_empty(),
                identities_bound: row.bound,
                actor_is_drafter: row.drafter,
                actor_decided_prior_step: row.repeated,
                merge_requested: false,
            },
        });
    }
    Ok(facts)
}

#[derive(sqlx::FromRow)]
struct FactRow {
    id: Uuid,
    bound: bool,
    drafter: bool,
    repeated: bool,
    participant: bool,
    requester: bool,
    completed: bool,
    assigned_user_id: Option<Uuid>,
    eligible_user_ids: Option<Vec<Uuid>>,
    required_grant: Option<String>,
    target_kind: String,
    target_ref: String,
    proposal: serde_json::Value,
}
