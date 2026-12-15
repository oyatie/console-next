// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::*;
use console_platform_authz::cedar_pbac::actions::{org_change_sole_holder, org_change_step_decide};
use console_settings_domain::SettingValue;

/// The viewer's first pending stored step eligible for case B, without granting a write.
/// Call after locking the request when using this snapshot to admit a decision.
/// All authority and identity facts use the ordinary decision fact loader.
///
/// # Errors
/// Database, settings and Cedar failures refuse eligibility.
pub async fn sole_holder_eligibility_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    id: Uuid,
) -> Result<Option<Uuid>, PgOrgChangeError> {
    Ok(sole_holder_facts_in_tx(tx, org, actor, id)
        .await?
        .map(|(step, _)| step))
}

pub(super) async fn sole_holder_facts_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    id: Uuid,
) -> Result<Option<(Uuid, bool)>, PgOrgChangeError> {
    let scope = super::StepDecisionScope::Request(id);
    let Some(viewer) = super::step_decision_facts_in_tx(tx, org, actor, scope.clone())
        .await?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    let step: Option<Uuid> = sqlx::query_scalar(
        "SELECT s.id FROM org_change_approval_steps s JOIN org_change_requests r ON r.id=s.request_id \
         WHERE r.org_id=$1 AND r.id=$2 AND r.status='IN_APPROVAL' AND s.decision='PENDING' \
           AND s.round = (SELECT COALESCE(MAX(m.round), 1) FROM org_change_approval_steps m \
                          WHERE m.org_id=r.org_id AND m.request_id=r.id) \
         ORDER BY s.step_order LIMIT 1",
    ).bind(org.as_uuid()).bind(id).fetch_optional(tx.as_mut()).await?;
    let mut facts = org_change_sole_holder::Facts {
        holds_permission: viewer.decision.holds_permission && !viewer.delegated,
        identities_bound: viewer.decision.identities_bound,
        requires_exception: viewer.decision.actor_is_drafter
            || viewer.decision.actor_decided_prior_step,
        // A request already in approval was routed by the policy as configured, setup or not.
        routed: approval_route_configured_in_tx(
            tx.as_mut(),
            org,
            SettingKey::ApprovalPolicyOrgStructure,
        )
        .await?,
        sole_holder_allowed: sole_holder_allowed_in_tx(tx, org).await?,
        pending: step.is_some(),
        other_holder: false,
    };
    let allowed = |f| {
        org_change_sole_holder::decide(&actor.to_string(), &org.to_string(), &org.to_string(), f)
            .map_err(|_| KernelError::forbidden("org sole-holder facts unavailable"))
    };
    // Avoid loading the holder set for a viewer who cannot receive an offer.
    if !allowed(org_change_sole_holder::Facts { ..facts })? {
        return Ok(None);
    }
    let candidates = approval_candidates_in_tx(tx, org, actor).await?;
    for account in candidates {
        let Some(candidate) =
            super::step_decision_facts_in_tx(tx, org, UserId::from_uuid(account), scope.clone())
                .await?
                .into_iter()
                .next()
        else {
            return Ok(None);
        };
        let f = candidate.decision;
        if !f.holds_permission || candidate.delegated {
            continue;
        }
        if !f.identities_bound {
            facts.identities_bound = false;
            break;
        }
        match org_change_step_decide::enforce(
            &account.to_string(),
            &org.to_string(),
            &org.to_string(),
            f,
        ) {
            Ok(()) => {
                facts.other_holder = true;
                break;
            }
            Err(error) if error.code == Some("org_change_sod_violation") => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(allowed(org_change_sole_holder::Facts { ..facts })?
        .then_some(step)
        .flatten()
        .map(|step| (step, facts.other_holder)))
}

/// Whether the tenant lets a sole holder decide alone, with a step-up and a notice.
pub(super) async fn sole_holder_allowed_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
) -> Result<bool, PgOrgChangeError> {
    let now = sqlx::query_scalar("SELECT now()")
        .fetch_one(tx.as_mut())
        .await?;
    let settings = console_settings_adapter_postgres::resolve_in_tx(
        tx.as_mut(),
        org,
        &[SettingKey::AuthzSoleHolderMode],
        None,
        now,
    )
    .await?;
    Ok(settings
        .get(&SettingKey::AuthzSoleHolderMode)
        .and_then(|v| v.as_ref().ok())
        .map(|v| v.value)
        == Some(SettingValue::Code("step_up_notice_review")))
}

// This is only a superset; the ordinary fact loader and Cedar decide each candidate.
pub(super) async fn approval_candidates_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
) -> Result<Vec<Uuid>, PgOrgChangeError> {
    Ok(sqlx::query_scalar(
        "SELECT u.id FROM users u WHERE u.org_id=$1 AND u.is_active AND u.id<>$2 \
         AND (u.is_tenant_ops OR EXISTS(SELECT 1 FROM access_grants g \
           JOIN access_roles r ON r.org_id=g.org_id AND r.id=g.role_id \
           JOIN access_role_lines l ON l.org_id=r.org_id AND l.role_id=r.id AND l.version=r.version \
           WHERE g.org_id=u.org_id AND g.account_id=u.id AND g.status='ACTIVE' AND r.status='ACTIVE' AND g.valid_from<=now() \
             AND (g.effective_in_setup OR NOT EXISTS(SELECT 1 FROM tenant_phase p WHERE p.org_id=u.org_id AND p.phase='SETUP')) \
             AND (g.valid_to IS NULL OR g.valid_to>now()) \
             AND l.domain='org' AND 'approve'=ANY(l.levels)))",
    ).bind(org.as_uuid()).bind(actor.as_uuid()).fetch_all(tx.as_mut()).await?)
}

#[cfg(test)]
#[path = "sole_holder_tests.rs"]
mod tests;
