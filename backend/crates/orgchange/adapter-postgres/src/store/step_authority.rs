// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who may decide an org-change request's pending step, and on whose authority.
//!
//! Admission, the approvals boxes, the sole-holder offer and bulk all read this one rule.
//! A step names its deciders (eligible heads or a named user) or leaves the step to every
//! approver. A named decider who can no longer approve (grant revoked, account deactivated)
//! drops out, and a step left with no named decider falls to every approver instead of
//! sticking. A step may also require an Access grant, which the deciding authority holds.
use crate::*;
use console_platform_authz::{
    access::{NodeKind, NodeRef},
    cedar_pbac::visible::{DecisionFacts, load_facts},
};
use std::collections::HashMap;

// shortcut: approval authority is tenant-wide `org_change_approve`, so a head with a
// scoped grant only cannot decide and their step falls to every approver; check the
// grant against the request's scope when scoped approval is wanted.
const APPROVE: &str = "org_change_approve";

/// Holds tenant-wide approval and, when named, the required grant. A grant key the
/// catalog does not know denies.
pub(crate) fn holds(facts: &DecisionFacts, org: OrgId, grant: Option<&str>) -> bool {
    let node = NodeRef {
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    };
    facts.authorize(APPROVE, node).unwrap_or(false)
        && grant.is_none_or(|g| facts.authorize(g, node).unwrap_or(false))
}

/// Whether `user` can approve at all now. An account whose facts do not load (inactive,
/// missing) cannot.
pub(crate) async fn can_approve_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    user: Uuid,
) -> Result<bool, PgOrgChangeError> {
    Ok(load_facts(tx, org, user)
        .await
        .is_ok_and(|f| holds(&f, org, None)))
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

/// One account's delegated authority, loaded once per call, and which named deciders
/// can still decide.
pub(crate) struct Authority {
    org: OrgId,
    actor: Uuid,
    delegators: Option<Vec<(Uuid, DecisionFacts)>>,
    able: HashMap<Uuid, bool>,
}

impl Authority {
    pub(crate) fn new(org: OrgId, actor: UserId) -> Self {
        Self {
            org,
            actor: *actor.as_uuid(),
            delegators: None,
            able: HashMap::new(),
        }
    }

    /// Active delegators who can approve themselves, newest delegation first.
    pub(crate) async fn delegators(
        &mut self,
        tx: Tx<'_, '_>,
    ) -> Result<&[(Uuid, DecisionFacts)], PgOrgChangeError> {
        if self.delegators.is_none() {
            let mut loaded = Vec::new();
            let actor = UserId::from_uuid(self.actor);
            for d in super::approval_policy::active_delegators_in_tx(tx, self.org, actor).await? {
                if let Ok(facts) = load_facts(tx, self.org, d).await
                    && holds(&facts, self.org, None)
                {
                    loaded.push((d, facts));
                }
            }
            self.delegators = Some(loaded);
        }
        Ok(self.delegators.as_deref().unwrap_or_default())
    }

    async fn deciders(
        &mut self,
        tx: Tx<'_, '_>,
        gate: &StepGate,
    ) -> Result<Vec<Uuid>, PgOrgChangeError> {
        let mut out = Vec::new();
        for holder in &gate.holders {
            let able = match self.able.get(holder) {
                Some(able) => *able,
                None => {
                    let able = can_approve_in_tx(tx, self.org, *holder).await?;
                    self.able.insert(*holder, able);
                    able
                }
            };
            if able {
                out.push(*holder);
            }
        }
        Ok(out)
    }

    /// The authorities that let the actor decide `gate`'s step: `[None]` when their own
    /// does, otherwise each delegator `d` whose does, as `Some(d)`.
    pub(crate) async fn admitting(
        &mut self,
        tx: Tx<'_, '_>,
        own: &DecisionFacts,
        gate: &StepGate,
    ) -> Result<Vec<Option<Uuid>>, PgOrgChangeError> {
        let deciders = self.deciders(tx, gate).await?;
        let named = |id: Uuid| deciders.is_empty() || deciders.contains(&id);
        let (org, actor, grant) = (self.org, self.actor, gate.grant.as_deref());
        if named(actor) && holds(own, org, grant) {
            return Ok(vec![None]);
        }
        let mut out = Vec::new();
        for (delegator, facts) in self.delegators(tx).await? {
            if (named(actor) || named(*delegator)) && holds(facts, org, grant) {
                out.push(Some(*delegator));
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
    request: (Uuid, i16, Uuid),
    gate: &StepGate,
) -> Result<Option<Uuid>, PgOrgChangeError> {
    let (request_id, round, drafted_by) = request;
    let own = load_facts(tx, org, *actor.as_uuid()).await?;
    let mut authority = Authority::new(org, actor);
    let mut sod: Option<&'static str> = None;
    for candidate in authority.admitting(tx, &own, gate).await? {
        let Some(delegator) = candidate else {
            return Ok(None);
        };
        match super::approval_policy::delegator_violates_sod_in_tx(
            tx, org, request_id, round, drafted_by, delegator,
        )
        .await?
        {
            Some(reason) => {
                sod.get_or_insert(reason);
            }
            None => return Ok(Some(delegator)),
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
    steps: &[super::approval_policy::PlannedStep],
) -> Result<(), PgOrgChangeError> {
    let drafter = UserId::from_uuid(drafted_by);
    let approvers = super::sole_holder::approval_candidates_in_tx(tx, org, drafter).await?;
    let mut facts: HashMap<Uuid, Option<DecisionFacts>> = HashMap::new();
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
                facts.insert(*user, load_facts(tx, org, *user).await.ok());
            }
            if facts[user].as_ref().is_some_and(|f| holds(f, org, grant)) {
                decidable = true;
                break;
            }
        }
        if decidable
            || (!named
                && load_facts(tx, org, drafted_by)
                    .await
                    .is_ok_and(|f| holds(&f, org, grant))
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
