//! AX-3: the tenant compiler. Role lines become Cedar templates, grants become
//! links, and platform policies sit beside them (access-model §4.2):
//!
//! * `platform.isolation` — a `forbid` across tenants (GR-1);
//! * `platform.ops` — the ops account's break-glass `permit` (GR-3). Tenant
//!   policy is permit-only from role lines here, so nothing can deny ops.
//!
//! Fail-closed (GR-4): any parse, link or strict-validation error or warning
//! refuses the slice, and any evaluation diagnostic error or incomplete
//! ancestor chain is an error, never an allow. Only the subject's own grants
//! are linked (the per-principal slice, §4.4).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::str::FromStr;
use std::sync::{Mutex, OnceLock, PoisonError};

use cedar_policy::{
    Authorizer, Context, Decision, Entities, Entity, EntityId, EntityTypeName, EntityUid, Policy,
    PolicyId, PolicySet, Request, RestrictedExpression, Schema, SlotId, Template, ValidationMode,
    Validator,
};
use uuid::Uuid;

use super::catalog::{Domain, Level, action_group};
use super::model::{AccessSubject, NodeKind, NodePath};

/// Why the engine could not decide (always a deny for the caller).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AccessEngineError {
    #[error("access schema: {0}")]
    Schema(String),
    #[error("access policy set: {0}")]
    Compile(String),
    #[error("authz_fact_missing: {0}")]
    FactMissing(String),
    #[error("access evaluation: {0}")]
    Evaluation(String),
}

pub use super::cedar_schema::{
    ATTENDANCE_READ, BULK_APPOINTMENT, GO_LIVE_RECEIPT_READ, PAST_PEOPLE_NAMES, PEOPLE_NAMES,
    PRIVACY_REQUEST_INTAKE_READ, SETTINGS_RUNTIME_READ, schema_source,
};

const PLATFORM_POLICIES: [(&str, &str); 3] = [
    (
        "platform.isolation",
        "forbid (principal, action, resource) unless { resource.org == principal.org };",
    ),
    (
        "platform.ops",
        "permit (principal, action, resource) when { principal.is_ops };",
    ),
    (
        "platform.settings_runtime",
        "permit (principal, action == Action::\"settings_runtime_read\", resource);",
    ),
];

#[cfg(test)]
thread_local! {
    /// Policies, templates and links strictly validated on this thread: the work a compile does.
    pub(super) static VALIDATED_POLICIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Role lines (template text, node kind) that passed strict validation in this
/// process. Roles store normalized level sets, so this stays within the catalog's
/// domains × level sets × node kinds.
fn validated_lines<T>(f: impl FnOnce(&mut HashSet<(String, NodeKind)>) -> T) -> T {
    static SEEN: OnceLock<Mutex<HashSet<(String, NodeKind)>>> = OnceLock::new();
    // The set only ever holds passed lines, so a poisoned lock's contents stay sound.
    f(&mut SEEN
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner))
}

fn schema() -> Result<&'static Schema, AccessEngineError> {
    static SCHEMA: OnceLock<Result<Schema, String>> = OnceLock::new();
    SCHEMA
        .get_or_init(|| Schema::from_str(&schema_source()).map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|e| AccessEngineError::Schema(e.clone()))
}

fn uid(ty: &str, id: &str) -> Result<EntityUid, AccessEngineError> {
    let ty = EntityTypeName::from_str(ty).map_err(|e| AccessEngineError::Compile(e.to_string()))?;
    Ok(EntityUid::from_type_name_and_id(ty, EntityId::new(id)))
}

fn node_uid(kind: NodeKind, id: Uuid) -> Result<EntityUid, AccessEngineError> {
    uid(kind.cedar_type(), &id.to_string())
}

fn compile_err(e: impl std::fmt::Display) -> AccessEngineError {
    AccessEngineError::Compile(e.to_string())
}

/// The template source of one role line.
#[must_use]
pub fn template_source(domain: Domain, levels: &[super::catalog::Level]) -> String {
    let actions: Vec<String> = levels
        .iter()
        .map(|l| format!("Action::\"{}\"", action_group(domain, *l)))
        .collect();
    format!(
        "permit (principal in ?principal, action in [{}], resource in ?resource);",
        actions.join(", ")
    )
}

/// A compiled per-principal slice: platform policies, the templates of the
/// subject's role versions, one link per held grant × line.
#[derive(Debug)]
pub struct AccessSlice {
    policies: PolicySet,
    subject: Vec<Entity>,
    principal: EntityUid,
    org: String,
}

impl AccessSlice {
    /// # Errors
    /// Any schema, parse, link or strict-validation error or warning.
    pub fn compile(subject: &AccessSubject) -> Result<Self, AccessEngineError> {
        tracing::debug!(account = %subject.account, phase = ?subject.phase, "compiling Cedar access slice");
        crate::cedar_stack::with_cedar_stack(|| {
            let schema = schema()?;
            // The validator checks each policy, template and link on its own, from its
            // text and slot types alone, against a fixed schema. So the platform policies
            // pass once per process and a role line once per (template text, node kind);
            // only what this process has not yet seen pass is validated here.
            static PLATFORM_VALIDATED: OnceLock<()> = OnceLock::new();
            let platform_validated = PLATFORM_VALIDATED.get().is_some();
            let mut policies = PolicySet::new();
            let mut unchecked = PolicySet::new();
            let mut new_lines = Vec::new();
            for (id, src) in PLATFORM_POLICIES {
                let policy = Policy::parse(Some(PolicyId::new(id)), src).map_err(compile_err)?;
                if !platform_validated {
                    unchecked.add(policy.clone()).map_err(compile_err)?;
                }
                policies.add(policy).map_err(compile_err)?;
            }
            // Template id → the text its links run, so a line is keyed by what was linked.
            let mut templates: BTreeMap<String, String> = BTreeMap::new();
            for grant in &subject.grants {
                let target = grant.scope.node().ok_or_else(|| {
                    AccessEngineError::FactMissing(format!("grant {} has no scope", grant.grant_id))
                })?;
                for line in &grant.lines {
                    let template_id = format!(
                        "t:{}:{}:{}",
                        grant.role_id,
                        grant.role_version,
                        line.domain.as_str()
                    );
                    let src = if let Some(src) = templates.get(&template_id) {
                        src.clone()
                    } else {
                        let src = template_source(line.domain, &line.levels);
                        let template =
                            Template::parse(Some(PolicyId::new(&template_id)), src.clone())
                                .map_err(compile_err)?;
                        policies.add_template(template).map_err(compile_err)?;
                        templates.insert(template_id.clone(), src.clone());
                        src
                    };
                    let slots = HashMap::from([
                        (
                            SlotId::principal(),
                            uid("Grant", &grant.grant_id.to_string())?,
                        ),
                        (SlotId::resource(), node_uid(target.kind, target.id)?),
                    ]);
                    let link_id = format!("l:{}:{}", grant.grant_id, line.domain.as_str());
                    policies
                        .link(
                            PolicyId::new(&template_id),
                            PolicyId::new(&link_id),
                            slots.clone(),
                        )
                        .map_err(compile_err)?;
                    let line_key = (src, target.kind);
                    if validated_lines(|seen| seen.contains(&line_key)) {
                        continue;
                    }
                    let id = PolicyId::new(&template_id);
                    if unchecked.template(&id).is_none() {
                        let template = policies.template(&id).cloned().ok_or_else(|| {
                            compile_err(format!("template {template_id} is not in the slice"))
                        })?;
                        unchecked.add_template(template).map_err(compile_err)?;
                    }
                    unchecked
                        .link(id, PolicyId::new(link_id), slots)
                        .map_err(compile_err)?;
                    new_lines.push(line_key);
                }
            }
            if !platform_validated || !new_lines.is_empty() {
                #[cfg(test)]
                VALIDATED_POLICIES.set(
                    VALIDATED_POLICIES.get()
                        + unchecked.templates().count()
                        + unchecked.policies().count(),
                );
                let result =
                    Validator::new(schema.clone()).validate(&unchecked, ValidationMode::Strict);
                if !result.validation_passed_without_warnings() {
                    let detail: Vec<String> = result
                        .validation_errors()
                        .map(ToString::to_string)
                        .chain(result.validation_warnings().map(ToString::to_string))
                        .collect();
                    return Err(AccessEngineError::Compile(detail.join("; ")));
                }
                let _ = PLATFORM_VALIDATED.set(());
                validated_lines(|seen| seen.extend(new_lines));
            }
            let org = subject.org.as_uuid().to_string();
            let principal = uid("Account", &subject.account.to_string())?;
            let grant_uids = subject
                .grants
                .iter()
                .map(|g| uid("Grant", &g.grant_id.to_string()))
                .collect::<Result<HashSet<_>, _>>()?;
            let mut entities = vec![
                Entity::new(
                    principal.clone(),
                    HashMap::from([
                        (
                            "org".to_owned(),
                            RestrictedExpression::new_string(org.clone()),
                        ),
                        (
                            "is_ops".to_owned(),
                            RestrictedExpression::new_bool(subject.is_ops),
                        ),
                    ]),
                    grant_uids.clone(),
                )
                .map_err(compile_err)?,
            ];
            for grant in grant_uids {
                entities.push(Entity::with_uid(grant));
            }
            Ok(Self {
                policies,
                subject: entities,
                principal,
                org,
            })
        })
    }

    /// Does the subject hold `action` (an operation key or a `domain::level`
    /// group) on `resource`?
    ///
    /// # Errors
    /// An incomplete or foreign ancestor chain (GR-27), or any Cedar error.
    pub fn allows(&self, action: &str, resource: &NodePath) -> Result<bool, AccessEngineError> {
        crate::cedar_stack::with_cedar_stack(|| {
            let schema = schema()?;
            let nodes = self.node_entities(resource)?;
            let target = resource
                .node()
                .ok_or_else(|| AccessEngineError::FactMissing("empty resource path".into()))?;
            let entities =
                Entities::from_entities(self.subject.iter().cloned().chain(nodes), Some(schema))
                    .map_err(|e| AccessEngineError::Evaluation(e.to_string()))?;
            let request = Request::new(
                self.principal.clone(),
                uid("Action", action)?,
                node_uid(target.kind, target.id)?,
                Context::empty(),
                Some(schema),
            )
            .map_err(|e| AccessEngineError::Evaluation(e.to_string()))?;
            let response = Authorizer::new().is_authorized(&request, &self.policies, &entities);
            let errors: Vec<String> = response
                .diagnostics()
                .errors()
                .map(ToString::to_string)
                .collect();
            if !errors.is_empty() {
                return Err(AccessEngineError::Evaluation(errors.join("; ")));
            }
            Ok(response.decision() == Decision::Allow)
        })
    }

    /// Whether this subject could grant every effective grant held by `target`.
    /// This is the same Cedar ceiling as a grant write: access edit plus every
    /// domain and level at each grant's scope. Intrinsic ops authority is never
    /// grantable through this path.
    ///
    /// # Errors
    /// Any Cedar compilation or evaluation error; callers must fail closed.
    pub fn can_grant_subject(&self, target: &AccessSubject) -> Result<bool, AccessEngineError> {
        if target.is_ops || target.org.as_uuid().to_string() != self.org {
            return Ok(false);
        }
        for grant in &target.grants {
            if !self.allows(&action_group(Domain::Access, Level::Edit), &grant.scope)? {
                return Ok(false);
            }
            for line in &grant.lines {
                for level in &line.levels {
                    if !self.allows(&action_group(line.domain, *level), &grant.scope)? {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }

    fn node_entities(&self, path: &NodePath) -> Result<Vec<Entity>, AccessEngineError> {
        // GR-27: Cedar accepts a parent of any type, so the shape is checked
        // here — every link one level up, ending at this tenant.
        let linked = path.0.windows(2).all(|w| {
            matches!(
                (w[0].kind, w[1].kind),
                (
                    NodeKind::Department,
                    NodeKind::Department | NodeKind::Workplace
                ) | (NodeKind::Workplace, NodeKind::LegalEntity)
                    | (NodeKind::LegalEntity, NodeKind::Tenant)
            )
        });
        let complete = linked
            && path
                .0
                .last()
                .is_some_and(|n| n.kind == NodeKind::Tenant && n.id.to_string() == self.org);
        if !complete {
            return Err(AccessEngineError::FactMissing(
                "the ancestor chain does not end at this tenant".into(),
            ));
        }
        let mut out = Vec::with_capacity(path.0.len());
        for (i, node) in path.0.iter().enumerate() {
            let parents = path
                .0
                .get(i + 1)
                .map(|p| node_uid(p.kind, p.id))
                .transpose()?
                .into_iter()
                .collect::<HashSet<_>>();
            let entity = Entity::new(
                node_uid(node.kind, node.id)?,
                HashMap::from([(
                    "org".to_owned(),
                    RestrictedExpression::new_string(self.org.clone()),
                )]),
                parents,
            )
            .map_err(compile_err)?;
            out.push(entity);
        }
        Ok(out)
    }
}
