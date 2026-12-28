// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who may change a department directly: `org_unit_manage`, and where it counts.

use axum::http::HeaderMap;
use console_entity_application::{Actor, EntityScope, OrgStructure, OrgStructureNode};
use console_kernel_core::KernelError;
use console_platform_authz::cedar_pbac::actions::org_unit_manage;
use console_platform_authz::{AuthorizationResource, Feature, Principal};
use uuid::Uuid;

use super::{Gate, Result, actor_of, principal, with_key};
use crate::EntityRestState;

/// Cedar `org_unit_manage` (direct department erase, abolition, department head and code), and
/// where it counts: the places `org_change_apply` is held over, whatever else the caller reads.
/// `None`: nowhere.
pub(super) fn changes_units_in(principal: &Principal) -> Option<EntityScope> {
    let resource = AuthorizationResource::org_wide(principal.org_id, "org_unit");
    console_platform_authz::cedar_pbac::enforce::enforce_action(
        principal,
        Feature::OrgUnitManage,
        resource,
        &org_unit_manage::decision_facts_at_a_place(principal),
    )
    .ok()?;
    Some(org_unit_manage::reach(principal).map_or(EntityScope::Tenant, EntityScope::Only))
}

/// A direct department writer: 403 unless Cedar allows `org_unit_manage`. Its scope is where that
/// right is held; the write refuses a department outside it, by the place it has then.
pub(crate) async fn unit_manager(s: &EntityRestState, headers: &HeaderMap) -> Result<Actor> {
    let principal = principal(s, headers).await?;
    let Some(scope) = changes_units_in(&principal) else {
        return Err(KernelError::forbidden("org_unit_manage is not allowed").into());
    };
    let mut actor = with_key(actor_of(&principal), headers)?;
    actor.scope = scope;
    Ok(actor)
}

/// Marks the records of `chart` that its reader may change: a legal entity or workplace by
/// `legal_entity_manage`, a department by the rule its direct writes refuse by. A day that is only
/// read leaves every mark off.
pub(crate) fn mark_chart(gate: &Gate, chart: &mut OrgStructure) {
    if chart.read.read_only {
        return;
    }
    let units = changes_units_in(&gate.principal);
    chart.can_manage = matches!(units, Some(EntityScope::Tenant));
    let units_at = |place: &[Uuid]| match &units {
        Some(EntityScope::Tenant) => true,
        Some(EntityScope::Only(ids)) => place.iter().any(|id| ids.contains(id)),
        None => false,
    };
    fn mark_units(nodes: &mut [OrgStructureNode], can: bool) {
        for node in nodes {
            node.can_manage = can;
            mark_units(&mut node.children, can);
        }
    }
    for entity in &mut chart.entities {
        entity.can_manage = gate.may(&[entity.id]);
        for workplace in &mut entity.children {
            let place = [entity.id, workplace.id];
            workplace.can_manage = gate.may(&place);
            mark_units(&mut workplace.children, units_at(&place));
        }
    }
    mark_units(&mut chart.unplaced, units_at(&[]));
}
