// SPDX-License-Identifier: LicenseRef-Proprietary
//! Active delegation lookup and delegator separation-of-duties checks for payroll approval steps.
use console_kernel_core::OrgId;
use console_platform_authz::{
    Feature,
    access::{NodeKind, NodeRef, parse_action_group},
    cedar_pbac::visible::{DecisionFacts, load_facts},
};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::lifecycle::LifecycleError;

/// The grant a step's role key names, when it names one (`domain::level`): the
/// deciding authority must hold it on top of payroll authority over the run.
pub(crate) fn required_grant(role_key: &str) -> Option<&str> {
    parse_action_group(role_key).map(|_| role_key)
}

/// Whether `facts` hold `grant` over a run: at its pay group's legal entity, or
/// tenant-wide for a run outside any pay group. No grant named holds.
pub fn holds_grant(
    facts: &DecisionFacts,
    org_id: Uuid,
    entity: Option<Uuid>,
    grant: Option<&str>,
) -> bool {
    let node = entity.map_or(
        NodeRef {
            kind: NodeKind::Tenant,
            id: org_id,
        },
        |id| NodeRef {
            kind: NodeKind::LegalEntity,
            id,
        },
    );
    grant.is_none_or(|g| facts.authorize(g, node).unwrap_or(false))
}

async fn active_delegators_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    actor: Uuid,
) -> Result<Vec<Uuid>, LifecycleError> {
    // Delegation dates are KST calendar days; a deactivated delegator lends nothing.
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT d.delegator_user_id FROM approval_delegations d \
         JOIN users a ON a.org_id = d.org_id AND a.id = d.delegator_user_id AND a.is_active \
         WHERE d.org_id = $1 AND d.delegate_user_id = $2 \
           AND d.valid_from <= $3 AND d.valid_to >= $3 \
           AND d.revoked_at IS NULL \
           AND (d.doc_classes IS NULL OR 'payroll_run' = ANY(d.doc_classes)) \
           AND COALESCE((SELECT p.allow_delegation FROM approval_policies p \
             WHERE p.org_id = $1 AND p.doc_class = 'payroll_run' AND p.active = true \
             ORDER BY p.version DESC LIMIT 1), true) \
         ORDER BY d.created_at DESC",
    )
    .bind(org_id)
    .bind(actor)
    .bind(crate::approval_steps::today_kst())
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows)
}

async fn delegator_violates_sod_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
    latest_round: i16,
    submitted_by: Option<Uuid>,
    delegator_id: Uuid,
) -> Result<Option<&'static str>, LifecycleError> {
    if let Some(maker_id) = submitted_by {
        let is_submitter: bool = sqlx::query_scalar(
            "SELECT ($2 = $3) OR COALESCE(d.maker_person IS NOT NULL AND d.maker_person = d.checker_person, false) \
             FROM public.console_decision_people($1, $2, $3) d",
        )
        .bind(org_id)
        .bind(maker_id)
        .bind(delegator_id)
        .fetch_one(tx.as_mut())
        .await?;
        if is_submitter {
            return Ok(Some("delegator submitted this payroll run"));
        }
    }
    let already_decided: bool = sqlx::query_scalar(
        "SELECT EXISTS( \
           SELECT 1 FROM payroll_run_approval_steps s \
           CROSS JOIN LATERAL public.console_decision_people($1, s.decided_by, $4) h \
           LEFT JOIN LATERAL public.console_decision_people($1, s.acted_as_delegate_for, $4) hd \
             ON s.acted_as_delegate_for IS NOT NULL \
           WHERE s.org_id = $1 AND s.run_id = $2 AND s.round = $3 AND s.decision <> 'PENDING' \
             AND (s.decided_by = $4 OR s.acted_as_delegate_for = $4 \
                  OR (h.maker_person IS NOT NULL AND h.maker_person = h.checker_person) \
                  OR (hd.maker_person IS NOT NULL AND hd.maker_person = hd.checker_person)) \
         )",
    )
    .bind(org_id)
    .bind(run_id)
    .bind(latest_round)
    .bind(delegator_id)
    .fetch_one(tx.as_mut())
    .await?;
    if already_decided {
        return Ok(Some("delegator already decided a step on this payroll run"));
    }
    Ok(None)
}

/// Whether `user` may decide a step of this run on their own grant: payroll
/// authority over its pay group (tenant-wide for a run outside any pay group),
/// and the step's named grant, if any. An account whose facts do not load
/// (deactivated, missing) decides nothing.
pub(super) async fn decides_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
    user: Uuid,
    grant: Option<&str>,
) -> Result<bool, LifecycleError> {
    let Ok(facts) = load_facts(tx, OrgId::from_uuid(org_id), user).await else {
        return Ok(false);
    };
    if grant.is_some() {
        let entity: Option<Uuid> = sqlx::query_scalar(
            "SELECT g.legal_entity_id FROM payroll_draft_runs r \
             JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id WHERE r.id = $1",
        )
        .bind(run_id)
        .fetch_optional(tx.as_mut())
        .await?;
        if !holds_grant(&facts, org_id, entity, grant) {
            return Ok(false);
        }
    }
    let group = crate::pay_groups::run_pay_group_in_tx(tx, run_id)
        .await
        .map_err(|e| LifecycleError::from(console_kernel_core::KernelError::from(e)))?;
    let manage = Feature::PayrollRunManage;
    let tenant = facts
        .authorize(
            manage.as_str(),
            NodeRef {
                kind: NodeKind::Tenant,
                id: org_id,
            },
        )
        .unwrap_or(false);
    let Some(group) = group else {
        return Ok(false);
    };
    let Some(group) = group else {
        return Ok(tenant);
    };
    if !facts
        .visible_pay_groups(tx, manage, &crate::pay_groups::RlsPayGroupFacts)
        .await?
        .contains(&group)
    {
        return Ok(false);
    }
    Ok(tenant
        || crate::pay_groups::incomplete_runs_in_tx(tx, &facts, manage, &[group], Some(run_id))
            .await?
            .is_empty())
}

/// The pending step being decided: its named holders and role key.
pub(crate) struct StepHolders<'a> {
    pub assigned: Option<Uuid>,
    pub eligible: Option<&'a [Uuid]>,
    pub role_key: &'a str,
}

/// Resolves `acted_as_delegate_for` for a payroll approval step decision,
/// honoring co-head `eligible_user_ids` and the step's named grant, and refusing
/// delegation when the delegator violates separation of duties.
pub(crate) async fn resolve_delegator_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    actor: Uuid,
    run_id: Uuid,
    (latest_round, submitted_by): (i16, Option<Uuid>),
    step: StepHolders<'_>,
) -> Result<Option<Uuid>, LifecycleError> {
    let StepHolders {
        assigned,
        eligible,
        role_key,
    } = step;
    let grant = required_grant(role_key);
    let actor_manages = decides_in_tx(tx, org_id, run_id, actor, grant).await?;
    let holders: Vec<Uuid> = match eligible {
        Some(ids) if !ids.is_empty() => ids.to_vec(),
        _ => assigned.into_iter().collect(),
    };
    // A named approver without payroll authority of their own falls through to
    // the delegation search below, so the delegator is recorded, or nobody is.
    if !holders.is_empty() && !(holders.contains(&actor) && !actor_manages) {
        if holders.contains(&actor) {
            return Ok(None);
        }
        let delegators = active_delegators_in_tx(tx, org_id, actor).await?;
        let mut sod_violation: Option<&'static str> = None;
        for delegator in delegators.into_iter().filter(|d| holders.contains(d)) {
            if !decides_in_tx(tx, org_id, run_id, delegator, grant).await? {
                continue;
            }
            if let Some(reason) = delegator_violates_sod_in_tx(
                tx,
                org_id,
                run_id,
                latest_round,
                submitted_by,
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
            return Err(LifecycleError::ApprovalDelegationSodViolation(
                reason.to_owned(),
            ));
        }
        return Err(LifecycleError::InvalidState(
            "approval step is assigned to another approver without active delegation".into(),
        ));
    }

    if actor_manages {
        return Ok(None);
    }

    let delegators = active_delegators_in_tx(tx, org_id, actor).await?;
    let mut sod_violation: Option<&'static str> = None;
    for delegator in delegators {
        if !decides_in_tx(tx, org_id, run_id, delegator, grant).await? {
            continue;
        }
        if let Some(reason) =
            delegator_violates_sod_in_tx(tx, org_id, run_id, latest_round, submitted_by, delegator)
                .await?
        {
            sod_violation.get_or_insert(reason);
            continue;
        }
        return Ok(Some(delegator));
    }
    if let Some(reason) = sod_violation {
        return Err(LifecycleError::ApprovalDelegationSodViolation(
            reason.to_owned(),
        ));
    }
    // Payroll authority itself is checked before the store; a named grant only here.
    if let Some(grant) = grant {
        return Err(LifecycleError::InvalidState(format!(
            "this approval step needs the {grant} grant, which neither you nor an active delegator holds"
        )));
    }
    Ok(None)
}
