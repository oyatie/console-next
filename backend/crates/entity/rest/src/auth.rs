//! Who may call what. Reads take `org_change_read`; department/team setup
//! units keep `org_change_apply`; legal entity, business registration and
//! workplace writes take their own Cedar action `legal_entity_manage`
//! (decisions #14.2), decided with the scope facts (decisions #15) and failing
//! closed; placement writes take `employee_directory_manage`. Restricted
//! personal fields (representatives, joint business operators) go only to
//! callers who may manage the record.

use axum::http::HeaderMap;
use console_entity_application::{Actor, EntityScope, Target};
use console_entity_domain::Refusal;
use console_hr_adapter_postgres::HrError;
use console_hr_adapter_postgres::authz::{Tier, authorize_hr_person_in, authorize_hr_place};
use console_kernel_core::{ErrorKind, KernelError, TraceContext};
use console_platform_authz::access::NodeKind;
use console_platform_authz::cedar_pbac::action_schema::compile_action_bundle;
use console_platform_authz::cedar_pbac::actions::legal_entity_manage;
use console_platform_authz::cedar_pbac::facts::evaluate_with_facts;
use console_platform_authz::{
    Action, AuthorizationRequest, AuthorizationResource, CedarEvaluation, Feature, PermissionLevel,
    Principal, Role, authorize_capability, permission_for,
};
use console_platform_db::with_org_conn;
use uuid::Uuid;

use crate::EntityRestState;
use crate::error::RestError;

type Result<T> = std::result::Result<T, RestError>;

#[derive(Clone, Copy)]
pub(crate) enum Need {
    Read,
    /// Department/team setup units: the org-change grant.
    Structure,
    People,
}

/// The tenant-wide reach, before [`scoped`] narrows it to the caller's grants.
const fn scope_of(_principal: &Principal) -> EntityScope {
    EntityScope::Tenant
}

/// The caller as an actor with their real reach (worst-case-08): reads,
/// counts and the Cedar scope facts stop at what their grants name.
async fn scoped(s: &EntityRestState, principal: &Principal) -> Result<Actor> {
    let mut actor = actor_of(principal);
    actor.scope = crate::reach::reach(&s.store, principal).await?;
    Ok(actor)
}

/// `legal_entity_manage` for a record whose own ids are `resource`.
pub(crate) fn may_manage(principal: &Principal, scope: &EntityScope, resource: &[Uuid]) -> bool {
    let feature = Feature::LegalEntityManage;
    let freshness = principal.authz_freshness;
    let Ok(bundle) = compile_action_bundle(principal.org_id, freshness.policy_version, feature)
    else {
        return false;
    };
    let request = AuthorizationRequest::new(
        principal.clone(),
        Action::new(feature),
        AuthorizationResource::org_wide(principal.org_id, "legal_entity"),
    )
    .with_subject_freshness(freshness);
    let facts = legal_entity_manage::decision_facts(principal, scope.granted(), resource);
    matches!(
        evaluate_with_facts(&request, &bundle, &facts),
        CedarEvaluation::Allow { .. }
    )
}

pub(crate) async fn principal(s: &EntityRestState, headers: &HeaderMap) -> Result<Principal> {
    let verifier = s.jwt_verifier.as_ref().ok_or_else(|| {
        Refusal::new(
            ErrorKind::Internal,
            "unavailable",
            "JWT verification is not configured",
        )
    })?;
    Ok(
        console_platform_request_context::resolve_principal(verifier, s.store.pool(), headers)
            .await?,
    )
}

pub(crate) fn actor_of(principal: &Principal) -> Actor {
    Actor {
        org: principal.org_id,
        user: principal.user_id,
        trace: TraceContext::generate(),
        command_id: None,
        scope: scope_of(principal),
    }
}

/// Decides `legal_entity_manage` for one record after the read (the reader's
/// verbs: worst-case-08 offers only what the grant allows).
pub(crate) struct Gate {
    pub(crate) principal: Principal,
    scope: EntityScope,
}

impl Gate {
    /// Whether the reader may manage the record whose own ids are `resource`.
    pub(crate) fn may(&self, resource: &[Uuid]) -> bool {
        may_manage(&self.principal, &self.scope, resource)
    }
}

/// Any authenticated active tenant user (for tenant-scoped reference reads
/// such as address lookup during self-service profile updates).
pub(crate) async fn tenant_actor(s: &EntityRestState, headers: &HeaderMap) -> Result<Actor> {
    let principal = principal(s, headers).await?;
    Ok(actor_of(&principal))
}

/// A reader, and whether it may see restricted personal fields of `target`.
pub(crate) async fn actor(
    s: &EntityRestState,
    headers: &HeaderMap,
    need: Need,
    target: Target,
) -> Result<(Actor, bool)> {
    let (actor, personal, _) = read_gate(s, headers, need, target).await?;
    Ok((actor, personal))
}

/// [`actor`], plus the gate that decides each record's verbs.
pub(crate) async fn read_gate(
    s: &EntityRestState,
    headers: &HeaderMap,
    need: Need,
    target: Target,
) -> Result<(Actor, bool, Gate)> {
    read_gate_for(s, principal(s, headers).await?, need, target).await
}

pub(crate) async fn read_gate_for(
    s: &EntityRestState,
    principal: Principal,
    need: Need,
    target: Target,
) -> Result<(Actor, bool, Gate)> {
    authorize_capability(&principal, Action::new(feature(need)))?;
    let actor = scoped(s, &principal).await?;
    // A record outside the reader's reach reads as one that does not exist.
    if !s.store.reaches(&actor, target).await? {
        return Err(Refusal::not_found(match target {
            Target::Entity(_) | Target::Tenant => "legal_entity_not_found",
            Target::Registration(_) => "registration_not_found",
            Target::Workplace(_) => "workplace_not_found",
        })
        .into());
    }
    let resource = s.store.target_ids(&actor, target).await?;
    let personal = may_manage(&principal, &actor.scope, &resource);
    let gate = Gate {
        principal,
        scope: actor.scope.clone(),
    };
    Ok((actor, personal, gate))
}

/// A write's actor: its `Idempotency-Key` (a UUID) is the command id, so a
/// retried request is applied once (INTEG-1).
fn with_key(mut actor: Actor, headers: &HeaderMap) -> Result<Actor> {
    let key = headers
        .get("Idempotency-Key")
        .ok_or_else(|| Refusal::field("Idempotency-Key", "required"))?;
    let id = key
        .to_str()
        .ok()
        .and_then(|k| Uuid::parse_str(k.trim()).ok())
        .ok_or_else(|| Refusal::field("Idempotency-Key", "invalid_uuid"))?;
    actor.command_id = Some(id);
    Ok(actor)
}

/// A writer whose door works across the tenant (setup units and batches, reorders under a
/// workplace or unit, company-text mapping). A caller whose reach stops short of the tenant is
/// refused before anything is read or written: these doors name no target its scope could hold.
pub(crate) async fn writer(s: &EntityRestState, headers: &HeaderMap, need: Need) -> Result<Actor> {
    let (actor, _, gate) = read_gate(s, headers, need, Target::Tenant).await?;
    with_key(whole_tenant(actor, &gate.principal, need)?, headers)
}

/// The capability a door of `need` checks.
const fn feature(need: Need) -> Feature {
    match need {
        Need::Read => Feature::OrgChangeRead,
        Need::Structure => Feature::OrgChangeApply,
        Need::People => Feature::EmployeeDirectoryManage,
    }
}

/// `actor` when its reach is the whole tenant and `need`'s own grant does not stop short of it;
/// 403 `scope_tenant_wide_only` otherwise. The reach spans every grant that reads records, so a
/// tenant-wide grant in another domain must not open a door that a narrower grant guards.
pub(crate) fn whole_tenant(actor: Actor, principal: &Principal, need: Need) -> Result<Actor> {
    let feature = feature(need);
    let narrower = !principal.is_tenant_ops
        && !(principal.roles.iter()).any(|r| permission_for(*r, feature) == PermissionLevel::Allow)
        && principal.scopes_for(feature).next().is_some()
        && principal
            .scopes_for(feature)
            .all(|g| g.kind != NodeKind::Tenant);
    if actor.scope.granted().is_some() || narrower {
        return Err(KernelError::forbidden(
            "this works on the whole tenant; a grant over all of it is needed",
        )
        .with_code("scope_tenant_wide_only")
        .into());
    }
    Ok(actor)
}

/// A placement writer must hold `employee_directory_manage` over both the person and the place,
/// decided as registration and transfers decide them, whatever other grants widen its reach. An
/// unknown person or place reads as one outside the scope.
pub(crate) async fn placement_writer(
    s: &EntityRestState,
    headers: &HeaderMap,
    employee: Uuid,
    entity: Option<Uuid>,
    workplace: Option<Uuid>,
) -> Result<Actor> {
    let (actor, _, gate) = read_gate(s, headers, Need::People, Target::Tenant).await?;
    let principal = gate.principal;
    let feature = Feature::EmployeeDirectoryManage;
    with_org_conn::<_, _, HrError>(s.store.pool(), actor.org, move |tx| {
        Box::pin(async move {
            authorize_hr_person_in(tx, &principal, feature, employee, Tier::Branch).await?;
            authorize_hr_place(tx, &principal, feature, (entity, workplace, None)).await
        })
    })
    .await
    .map_err(hr_refusal)?;
    with_key(actor, headers)
}

/// An HR refusal in this face's envelope.
fn hr_refusal(e: HrError) -> RestError {
    let kind = match e.status.as_u16() {
        403 => ErrorKind::Forbidden,
        404 => ErrorKind::NotFound,
        409 => ErrorKind::Conflict,
        422 => ErrorKind::Validation,
        _ => ErrorKind::Internal,
    };
    if kind == ErrorKind::Internal {
        tracing::error!(code = e.code, error = %e.message, "placement scope check fault");
        return Refusal::new(kind, "internal", "internal server error").into();
    }
    Refusal::new(kind, e.code, e.message).into()
}

/// A read over every person in the tenant: an [`actor`] of people whose
/// `employee_directory_manage` grant names the whole tenant (tenant ops and the legacy holders
/// hold it so).
pub(crate) async fn tenant_people(s: &EntityRestState, headers: &HeaderMap) -> Result<Actor> {
    let principal = principal(s, headers).await?;
    if !tenant_wide(&principal, Feature::EmployeeDirectoryManage) {
        return Err(KernelError::forbidden(
            "this works on the whole tenant; a grant over all of it is needed",
        )
        .with_code("scope_tenant_wide_only")
        .into());
    }
    let (actor, _) = actor(s, headers, Need::People, Target::Tenant).await?;
    Ok(actor)
}

/// A write over every person in the tenant: [`tenant_people`] with its `Idempotency-Key`.
pub(crate) async fn tenant_people_writer(
    s: &EntityRestState,
    headers: &HeaderMap,
) -> Result<Actor> {
    with_key(tenant_people(s, headers).await?, headers)
}

/// Whether `principal` holds `feature` over the whole tenant: tenant ops, or over all branches a
/// legacy holder role or a grant naming the tenant.
fn tenant_wide(principal: &Principal, feature: Feature) -> bool {
    principal.is_tenant_ops
        || (principal.session_branches().is_all()
            && (principal
                .roles
                .iter()
                .any(|r| matches!(r, Role::SuperAdmin | Role::Executive))
                || principal
                    .scopes_for(feature)
                    .any(|g| g.kind == NodeKind::Tenant)))
}

/// A legal entity, business registration or workplace writer:
/// `legal_entity_manage` on `target`.
pub(crate) async fn manager(
    s: &EntityRestState,
    headers: &HeaderMap,
    target: Target,
) -> Result<Actor> {
    Ok(manager_or_ops(s, headers, target).await?.0)
}

/// [`manager`], and whether the caller is the tenant ops account (the
/// break-glass second person, decisions #26 item d).
pub(crate) async fn manager_or_ops(
    s: &EntityRestState,
    headers: &HeaderMap,
    target: Target,
) -> Result<(Actor, bool)> {
    let principal = principal(s, headers).await?;
    let actor = scoped(s, &principal).await?;
    let resource = s.store.target_ids(&actor, target).await?;
    if !may_manage(&principal, &actor.scope, &resource) {
        return Err(KernelError::forbidden("legal_entity_manage is not allowed").into());
    }
    Ok((with_key(actor, headers)?, principal.is_tenant_ops))
}

/// A bulk legal entity and workplace writer (MR-29): `legal_entity_manage` on
/// every subject of the batch (C16: each one evaluated, any refusal denies all).
/// A dry run writes nothing and needs no `Idempotency-Key`.
pub(crate) async fn manager_of(
    s: &EntityRestState,
    headers: &HeaderMap,
    targets: &[Target],
    write: bool,
) -> Result<Actor> {
    let principal = principal(s, headers).await?;
    let actor = scoped(s, &principal).await?;
    // No subject (an empty batch) is checked as the tenant: never unchecked.
    let tenant = [Target::Tenant];
    for &target in if targets.is_empty() {
        &tenant[..]
    } else {
        targets
    } {
        let resource = s.store.target_ids(&actor, target).await?;
        if !may_manage(&principal, &actor.scope, &resource) {
            return Err(KernelError::forbidden("legal_entity_manage is not allowed").into());
        }
    }
    if write {
        with_key(actor, headers)
    } else {
        Ok(actor)
    }
}

// --- lane: CRUD ---
/// Cedar `org_unit_manage` (direct department erase, abolition, department
/// head and code): its one fact is a tenant-wide `org_change_apply` door (the
/// ops account holds it).
fn may_change_units(principal: &Principal) -> bool {
    let facts =
        console_platform_authz::cedar_pbac::actions::org_unit_manage::decision_facts(principal);
    let resource = AuthorizationResource::org_wide(principal.org_id, "org_unit");
    console_platform_authz::cedar_pbac::enforce::enforce_action(
        principal,
        Feature::OrgUnitManage,
        resource,
        &facts,
    )
    .is_ok()
}

/// A direct department writer: 403 unless Cedar allows `org_unit_manage`.
pub(crate) async fn unit_manager(s: &EntityRestState, headers: &HeaderMap) -> Result<Actor> {
    let principal = principal(s, headers).await?;
    if !may_change_units(&principal) {
        return Err(KernelError::forbidden("org_unit_manage is not allowed").into());
    }
    with_key(actor_of(&principal), headers)
}

/// A reader of a unit's records within the caller's reach (its end options and head
/// appointments), and whether it may act on them.
pub(crate) async fn unit_reader(s: &EntityRestState, headers: &HeaderMap) -> Result<(Actor, bool)> {
    let principal = principal(s, headers).await?;
    authorize_capability(&principal, Action::new(Feature::OrgChangeRead))?;
    Ok((scoped(s, &principal).await?, may_change_units(&principal)))
}

/// A reader of a legal entity's or workplace's end options, and whether it may manage `target`.
pub(crate) async fn record_reader(
    s: &EntityRestState,
    headers: &HeaderMap,
    target: Target,
) -> Result<(Actor, bool)> {
    actor(s, headers, Need::Read, target).await
}

#[cfg(test)]
#[path = "auth_tests.rs"]
mod tests;
