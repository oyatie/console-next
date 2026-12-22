// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who may decide an org-change request's pending step, and on whose authority.
//!
//! Admission, the approvals boxes, the sole-holder offer and bulk all read this one rule.
//! A step names its deciders (eligible heads or a named user) or leaves the step to every
//! approver. A named decider who can no longer approve (grant revoked, account deactivated)
//! drops out, and a step left with no named decider falls to every approver instead of
//! sticking. A step may also require an Access grant, which the deciding authority holds.
use super::draft_admission::RequestNodes;
use crate::*;
use console_platform_authz::{
    access::{NodeKind, NodeRef},
    cedar_pbac::visible::{DecisionFacts, load_facts},
};
use std::collections::HashMap;

const APPROVE: &str = "org_change_approve";
const READ: &str = "org_change_read";

// Reviewing a node does not authorize a directory lookup on its participants.
pub(super) fn reads_tenant(facts: &DecisionFacts, org: OrgId) -> bool {
    facts
        .authorize(
            READ,
            NodeRef {
                kind: NodeKind::Tenant,
                id: *org.as_uuid(),
            },
        )
        .unwrap_or(false)
}

/// One Cedar point decision; an unknown node or a Cedar error denies.
trait Decide {
    fn decide(&self, action: &str, node: NodeRef) -> bool;
    /// Whether the tenant's tree holds `node`, dissolved or unplaced included.
    fn knows(&self, node: NodeRef) -> bool;
}

impl Decide for DecisionFacts {
    fn decide(&self, action: &str, node: NodeRef) -> bool {
        self.authorize(action, node).unwrap_or(false)
    }
    fn knows(&self, node: NodeRef) -> bool {
        DecisionFacts::knows(self, node)
    }
}

impl<T: Decide> Decide for &T {
    fn decide(&self, action: &str, node: NodeRef) -> bool {
        (**self).decide(action, node)
    }
    fn knows(&self, node: NodeRef) -> bool {
        (**self).knows(node)
    }
}

/// One immutable account snapshot per read or decision. A queue may contain
/// many requests for the same department. Never reuse a verdict on a different node.
struct Reviewer<F> {
    facts: F,
    tenant: NodeRef,
    decisions: HashMap<String, HashMap<NodeRef, bool>>,
}

impl<F: Decide> Reviewer<F> {
    fn new(facts: F, org: OrgId) -> Self {
        Self {
            facts,
            tenant: NodeRef {
                kind: NodeKind::Tenant,
                id: *org.as_uuid(),
            },
            decisions: HashMap::new(),
        }
    }

    fn permits(&mut self, action: &str, nodes: &RequestNodes) -> bool {
        let facts = &self.facts;
        let known = nodes.iter().all(|node| facts.knows(*node));
        let decisions = self.decisions.entry(action.to_owned()).or_default();
        let mut decide = |node: NodeRef| {
            *decisions
                .entry(node)
                .or_insert_with(|| facts.decide(action, node))
        };
        // A tenant-wide holder loses nothing: a dissolved or unplaced unit has no path to the
        // tenant, so only a scoped reviewer needs every node covered. A node this tenant does
        // not hold, such as another tenant's unit, denies everyone.
        (known && decide(self.tenant))
            || (!nodes.is_empty() && nodes.iter().all(|node| decide(*node)))
    }

    fn holds(&mut self, nodes: &RequestNodes, grant: Option<&str>) -> bool {
        self.permits(READ, nodes)
            && self.permits(APPROVE, nodes)
            && grant.is_none_or(|g| self.permits(g, nodes))
    }
}

/// Whether a named reviewer still has authority over the whole request.
pub(super) async fn can_approve_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    user: Uuid,
    nodes: &RequestNodes,
) -> Result<bool, PgOrgChangeError> {
    Ok(load_facts(tx, org, user)
        .await
        .is_ok_and(|f| Reviewer::new(f, org).holds(nodes, None)))
}

/// The pending step's named deciders and required grant, as planned.
#[derive(Debug, Default)]
pub(crate) struct StepGate {
    pub holders: Vec<Uuid>,
    pub grant: Option<String>,
}

impl StepGate {
    pub(crate) fn new(
        assigned: Option<Uuid>,
        eligible: Option<Vec<Uuid>>,
        grant: Option<String>,
    ) -> Self {
        let holders = match eligible {
            Some(ids) if !ids.is_empty() => ids,
            _ => assigned.into_iter().collect(),
        };
        Self { holders, grant }
    }
}

/// Cache live account facts for this batch. Each step still has its own
/// named reviewers, additional grant and complete set of affected nodes.
pub(super) struct Authority<'a> {
    org: OrgId,
    actor: Uuid,
    own: Reviewer<&'a DecisionFacts>,
    delegators: Option<Vec<Uuid>>,
    others: HashMap<Uuid, Option<Reviewer<DecisionFacts>>>,
}

impl<'a> Authority<'a> {
    pub(super) fn new(org: OrgId, actor: UserId, own: &'a DecisionFacts) -> Self {
        Self {
            org,
            actor: *actor.as_uuid(),
            own: Reviewer::new(own, org),
            delegators: None,
            others: HashMap::new(),
        }
    }

    pub(super) fn reads(&mut self, nodes: &RequestNodes) -> bool {
        self.own.permits(READ, nodes)
    }

    async fn holds(
        &mut self,
        tx: Tx<'_, '_>,
        user: Uuid,
        nodes: &RequestNodes,
        grant: Option<&str>,
    ) -> bool {
        if user == self.actor {
            return self.own.holds(nodes, grant);
        }
        if let std::collections::hash_map::Entry::Vacant(entry) = self.others.entry(user) {
            let org = self.org;
            entry.insert(
                load_facts(tx, org, user)
                    .await
                    .ok()
                    .map(|f| Reviewer::new(f, org)),
            );
        }
        self.others
            .get_mut(&user)
            .and_then(Option::as_mut)
            .is_some_and(|reviewer| reviewer.holds(nodes, grant))
    }

    /// A delegate must have one authority that covers the entire proposal.
    /// Combining partial grants from different delegators would widen access.
    pub(super) async fn admitting(
        &mut self,
        tx: Tx<'_, '_>,
        nodes: &RequestNodes,
        gate: &StepGate,
    ) -> Result<Vec<Option<Uuid>>, PgOrgChangeError> {
        let mut deciders = Vec::new();
        for &holder in &gate.holders {
            if self.holds(tx, holder, nodes, None).await {
                deciders.push(holder);
            }
        }
        let named = |id: Uuid| deciders.is_empty() || deciders.contains(&id);
        let grant = gate.grant.as_deref();
        if named(self.actor) && self.own.holds(nodes, grant) {
            return Ok(vec![None]);
        }
        if self.delegators.is_none() {
            self.delegators = Some(
                super::approval_policy::active_delegators_in_tx(
                    tx,
                    self.org,
                    UserId::from_uuid(self.actor),
                )
                .await?,
            );
        }
        let mut out = Vec::new();
        for delegator in self.delegators.clone().unwrap_or_default() {
            if (named(self.actor) || named(delegator))
                && self.holds(tx, delegator, nodes, grant).await
            {
                out.push(Some(delegator));
            }
        }
        Ok(out)
    }
}

/// The authority a decision on the step is taken under: `None` the actor's own,
/// `Some(d)` delegator `d`'s, refusing when none admits the actor or every delegator
/// fails separation of duties.
pub(crate) async fn decision_authority_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    request: (Uuid, i16, &RequestRow),
    gate: &StepGate,
) -> Result<(Option<Uuid>, bool), PgOrgChangeError> {
    let (request_id, round, row) = request;
    let drafted_by = row.drafted_by;
    let own = load_facts(tx, org, *actor.as_uuid()).await?;
    // A unit named by label reaches no node, so only a tenant-wide holder decides it.
    let nodes = row.nodes(&own, org).unwrap_or_default();
    let tenant_read = reads_tenant(&own, org);
    let mut authority = Authority::new(org, actor, &own);
    let mut sod: Option<&'static str> = None;
    for candidate in authority.admitting(tx, &nodes, gate).await? {
        let Some(delegator) = candidate else {
            return Ok((None, tenant_read));
        };
        match super::approval_policy::delegator_violates_sod_in_tx(
            tx, org, request_id, round, drafted_by, delegator,
        )
        .await?
        {
            Some(reason) => {
                sod.get_or_insert(reason);
            }
            None => return Ok((Some(delegator), tenant_read)),
        }
    }
    Err(match sod {
        Some(reason) => {
            KernelError::conflict(reason).with_code("approval_delegation_sod_violation")
        }
        None => KernelError::forbidden("this approval step is not yours to decide")
            .with_code("org_change.refuse.missing_grant"),
    }
    .into())
}

/// Refuses a planned route with a step nobody but its drafter can decide, naming the step,
/// unless the drafter may decide it alone: the sole-holder fallback, when the tenant takes
/// it and the step falls to every approver. Only decision rights count here: a decider
/// whose identity turns out unbound is still refused when they decide.
// shortcut: each step is checked alone, so under the `refuse` sole-holder mode a route with
// more steps than other deciders still submits and stalls where one decider would take two
// steps; match deciders to steps when a tenant hits it.
pub(crate) async fn refuse_undecidable_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    drafted_by: Uuid,
    nodes: &RequestNodes,
    steps: &[super::approval_policy::PlannedStep],
) -> Result<(), PgOrgChangeError> {
    let drafter = UserId::from_uuid(drafted_by);
    let approvers = super::sole_holder::approval_candidates_in_tx(tx, org, drafter).await?;
    let mut facts: HashMap<Uuid, Option<Reviewer<DecisionFacts>>> = HashMap::new();
    for step in steps {
        let grant = step.required_grant.as_deref();
        let gate = StepGate::new(step.assigned_user_id, step.eligible_user_ids.clone(), None);
        let named = !gate.holders.is_empty();
        let pool = if named { &gate.holders } else { &approvers };
        let mut decidable = false;
        for user in pool {
            if super::approval_policy::same_person_in_tx(tx, org, drafted_by, *user).await? {
                continue;
            }
            if !facts.contains_key(user) {
                facts.insert(
                    *user,
                    load_facts(tx, org, *user)
                        .await
                        .ok()
                        .map(|f| Reviewer::new(f, org)),
                );
            }
            if facts
                .get_mut(user)
                .and_then(Option::as_mut)
                .is_some_and(|r| r.holds(nodes, grant))
            {
                decidable = true;
                break;
            }
        }
        if decidable
            || (!named
                && load_facts(tx, org, drafted_by)
                    .await
                    .is_ok_and(|f| Reviewer::new(f, org).holds(nodes, grant))
                && super::sole_holder::sole_holder_allowed_in_tx(tx, org).await?)
        {
            continue;
        }
        let label = grant.unwrap_or(&step.role_key);
        return Err(KernelError::conflict(format!(
            "approval step {} ({label}) can be decided by nobody but its drafter",
            step.step_order
        ))
        .with_code("approval_step_undecidable")
        .into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "step_authority_tests.rs"]
mod tests;
