// SPDX-License-Identifier: LicenseRef-Proprietary
//! A chart is the one entity read that can be confined to department nodes.
//! Never turn the parent workplaces into grants for other entity operations.
use crate::{EntityRestState, auth, error::RestError};
use axum::http::HeaderMap;
use console_entity_adapter_postgres::{PgEntityError, PgEntityStore};
use console_entity_application::{AsOfQuery, OrgStructure, Target};
use console_entity_domain::Refusal;
use console_kernel_core::KernelError;
use console_platform_authz::{
    Feature, PermissionLevel, Principal, access::NodeKind, cedar_pbac::visible::load_facts,
    permission_for,
};
use console_platform_db::with_org_snapshot;

pub(crate) async fn read(
    state: &EntityRestState,
    headers: &HeaderMap,
    query: AsOfQuery,
) -> Result<(Principal, OrgStructure), RestError> {
    let principal = auth::principal(state, headers).await?;
    let feature = Feature::OrgChangeRead;
    // The org reads' rule: a built-in role that reads org changes reads the whole chart, so a
    // narrower custom grant never takes it away.
    let by_role = principal
        .roles
        .iter()
        .any(|role| permission_for(*role, feature) == PermissionLevel::Allow);
    let confined = !principal.is_tenant_ops
        && principal.support.is_none()
        && !by_role
        && principal.scopes_for(feature).next().is_some()
        && principal
            .scopes_for(feature)
            .all(|g| g.kind == NodeKind::Department);
    if !confined {
        let (actor, _, gate) =
            auth::read_gate_for(state, principal, auth::Need::Read, Target::Tenant).await?;
        let options = crate::asof::validated(state, &actor, query.parse()).await?;
        let mut tree = state.store.org_structure_at(&actor, options).await?;
        auth::mark_chart(&gate, &mut tree);
        auth::mark_proposals(state, &gate.principal, &mut tree).await?;
        return Ok((gate.principal, tree));
    }
    let actor = auth::actor_of(&principal);
    let options = crate::asof::validated(state, &actor, query.parse()).await?;
    let (org, user) = (principal.org_id, *principal.user_id.as_uuid());
    let mut chart = with_org_snapshot::<_, _, PgEntityError>(state.store.pool(), org, move |tx| {
        Box::pin(async move {
            let pairs = load_facts(tx, org, user)
                .await?
                .permitted_department_placements(feature.as_str())
                .map_err(|_| KernelError::unavailable("chart authorization unavailable"))?;
            if pairs.is_empty() {
                return Err(Refusal::forbidden("out_of_scope", "no visible department").into());
            }
            PgEntityStore::department_chart_in(tx, options, &pairs).await
        })
    })
    .await?;
    auth::mark_proposals(state, &principal, &mut chart).await?;
    Ok((principal, chart))
}
