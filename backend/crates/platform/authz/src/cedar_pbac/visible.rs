// SPDX-License-Identifier: LicenseRef-Proprietary
//! Cedar decides node membership; D1 lowers the allowed IDs to bound SQL.
//! Load once inside the caller's RLS transaction and use that snapshot for both
//! point and set decisions, counts and links. Compose the filter with the tenant
//! floor, never OR it with another predicate. No live surface switches here.

use std::collections::BTreeMap;
use std::sync::Arc;

use console_kernel_core::{KernelError, OrgId, Timestamp};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

#[path = "visible_employee.rs"]
mod employee;
pub use employee::{EmployeePlacement, EmployeeVisibility};

#[path = "visible_pay_group.rs"]
mod pay_group;
pub use pay_group::{PayGroupFact, PayGroupFactLoader};

#[path = "visible_privacy.rs"]
mod privacy;

#[path = "visible_payroll_module.rs"]
mod payroll_module;
pub use payroll_module::{PayrollModuleFactLoader, require_payroll_module};

use crate::access::{
    AccessEngineError, AccessSlice, AccessSnapshot, NodeKind, NodePath, NodeRef,
    load_access_subject, scope_path,
};

use crate::access::load::dept_paths;

use super::authoring::Effect;
use super::residual::{
    LoweringTarget, ObjectPolicy, Predicate, PredicateValue, ResidualFilter, ResidualOp,
    SubjectAttrs, lower,
};

/// Immutable request facts. Only the loader can construct them. A read composition
/// may share one snapshot; writes reload after any policy, grant or tree change.
#[derive(Debug)]
pub struct DecisionFacts {
    access: Arc<AccessSnapshot>,
    paths: BTreeMap<NodeRef, NodePath>,
    /// Every node this tenant holds, voided ones included, whether or not it has a path.
    owned: std::collections::BTreeSet<NodeRef>,
    department_placements: BTreeMap<Uuid, NodePath>,
    roles: Vec<String>,
    org: OrgId,
    actor: Uuid,
    employee_id: Option<Uuid>,
}

impl DecisionFacts {
    /// Reuse this read request's subject and compiled policies for source decisions.
    ///
    /// # Errors
    /// A snapshot belonging to another tenant or account is refused.
    pub fn access_permissions(
        &self,
        org: OrgId,
        actor: Uuid,
    ) -> Result<(&crate::access::AccessSubject, &AccessSlice), KernelError> {
        self.access.permissions(org, actor)
    }

    /// Request writes use the live account and Cedar's access-management decision.
    ///
    /// # Errors
    /// A Cedar compilation or evaluation failure.
    pub fn authorize_access_request_write(
        &self,
        operation: &str,
        requester: Option<Uuid>,
        support_session: bool,
    ) -> Result<bool, String> {
        let can_manage = if matches!(operation, "DONE" | "DECLINED") {
            !self
                .permitted_nodes(&crate::access::action_group(
                    crate::access::Domain::Access,
                    crate::access::Level::Edit,
                ))
                .map_err(|e| e.to_string())?
                .is_empty()
        } else {
            false
        };
        super::actions::access_request_write::decide(
            &self.actor.to_string(),
            &self.org.to_string(),
            &self.roles,
            &[
                (
                    "support_session",
                    super::actions::Fact::Bool(support_session),
                ),
                ("operation", super::actions::Fact::Str(operation.to_owned())),
                (
                    "is_requester",
                    super::actions::Fact::Bool(requester == Some(self.actor)),
                ),
                ("can_manage", super::actions::Fact::Bool(can_manage)),
            ],
        )
    }

    /// Personal preference ownership uses the live account from this snapshot.
    pub fn authorize_employee_view(&self, org: OrgId, owner: Uuid) -> Result<bool, String> {
        super::actions::employee_view::decide(
            &self.actor.to_string(),
            &self.org.to_string(),
            &org.to_string(),
            self.actor == owner,
        )
    }

    /// The caller's employee link, resolved under the same tenant RLS snapshot.
    #[must_use]
    pub fn linked_employee_id(&self) -> Option<Uuid> {
        self.employee_id
    }

    /// Cedar self-service admission; pay grants never widen this record boundary.
    ///
    /// # Errors
    /// A Cedar compilation or evaluation failure.
    pub fn authorize_employee_self_read(&self, employee: Uuid) -> Result<bool, String> {
        super::actions::employee_self_read::decide(
            &self.actor.to_string(),
            &self.org.to_string(),
            self.employee_id == Some(employee),
        )
    }

    /// The same nodes for another account of the tenant, for asking many accounts about one record.
    ///
    /// # Errors
    /// As [`load_facts`].
    pub async fn for_account(
        self,
        tx: &mut Transaction<'_, Postgres>,
        actor: Uuid,
    ) -> Result<Self, KernelError> {
        let (roles, employee_id, access) = account_facts(tx, self.org, actor, None).await?;
        Ok(Self {
            access,
            roles,
            employee_id,
            actor,
            ..self
        })
    }

    /// `resource` and what it lies in, up to the tenant: where a grant must stand to reach it.
    pub fn path(&self, resource: NodeRef) -> &[NodeRef] {
        self.paths.get(&resource).map_or(&[], |path| &path.0)
    }

    /// Live role facts for Cedar actions retaining legacy-role compatibility.
    #[must_use]
    pub fn roles(&self) -> &[String] {
        &self.roles
    }

    /// Cedar point decision with the same facts the visible set consumes.
    /// Unknown, dissolved and foreign nodes deny; Cedar errors never allow.
    ///
    /// # Errors
    /// An unknown action or a Cedar evaluation failure.
    pub fn authorize(&self, action: &str, resource: NodeRef) -> Result<bool, AccessEngineError> {
        let Some(path) = self.paths.get(&resource) else {
            return Ok(false);
        };
        #[cfg(test)]
        DECISIONS.set(DECISIONS.get() + 1);
        match self.access.slice()?.allows(action, path) {
            // An incomplete/dissolved path cannot grant access to a node.
            Err(AccessEngineError::FactMissing(_)) => Ok(false),
            decision => decision,
        }
    }

    /// Nodes Cedar permits in this snapshot, for scope refusal evidence.
    /// Unknown and dissolved nodes never appear.
    ///
    /// # Errors
    /// An unknown action or a Cedar evaluation failure.
    pub fn permitted_nodes(&self, action: &str) -> Result<Vec<NodeRef>, AccessEngineError> {
        let mut nodes = Vec::new();
        for node in self.paths.keys() {
            if self.authorize(action, *node)? {
                nodes.push(*node);
            }
        }
        Ok(nodes)
    }

    /// D1 filter on a UUID column containing this resource type's scope node.
    /// Every included node is a Cedar permit; Rust never interprets grant scope.
    /// Tenant permits still enumerate IDs, so an unknown node cannot slip in.
    ///
    /// # Errors
    /// A Cedar evaluation failure, requiring the caller to refuse the read.
    pub fn visible(
        &self,
        action: &str,
        resource_type: NodeKind,
        column: &str,
        first_bind: usize,
    ) -> Result<ResidualFilter, AccessEngineError> {
        if first_bind == 0 {
            return Ok(ResidualFilter::deny_all());
        }
        // shortcut: scope-node policies only; load record facts before admitting record-dependent actions.
        let mut ids = Vec::new();
        for node in self.paths.keys().filter(|n| n.kind == resource_type) {
            if self.authorize(action, *node)? {
                ids.push(node.id.to_string());
            }
        }
        let policies = if ids.is_empty() {
            Vec::new()
        } else {
            vec![ObjectPolicy {
                effect: Effect::Permit,
                predicates: vec![Predicate {
                    field: "id".to_owned(),
                    op: ResidualOp::In,
                    value: PredicateValue::LiteralSet(ids),
                }],
            }]
        };
        Ok(lower(
            LoweringTarget::Uuid { column },
            &SubjectAttrs::default(),
            &policies,
            first_bind,
        ))
    }
}

#[cfg(test)]
thread_local! {
    /// Cedar point decisions made on this thread, so a test can bound a read's cost.
    pub(super) static DECISIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn db(error: sqlx::Error) -> KernelError {
    KernelError::internal(format!("Cedar facts unavailable: {error}"))
}

/// What is the account's own among the facts: its live roles, its employee link and what it may do.
async fn account_facts(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: Uuid,
    access: Option<Arc<AccessSnapshot>>,
) -> Result<(Vec<String>, Option<Uuid>, Arc<AccessSnapshot>), KernelError> {
    let account: Option<(Vec<String>, Option<Uuid>)> = sqlx::query_as(
        "SELECT u.roles, e.id FROM users u
         LEFT JOIN employees e ON e.org_id = u.org_id AND e.id = u.employee_id
         WHERE u.org_id = $1 AND u.id = $2 AND u.is_active",
    )
    .bind(org.as_uuid())
    .bind(actor)
    .fetch_optional(tx.as_mut())
    .await
    .map_err(db)?;
    let (roles, employee_id) =
        account.ok_or_else(|| KernelError::forbidden("Cedar facts require an active account"))?;
    let access = match access {
        Some(access) => access,
        None => Arc::new(AccessSnapshot::new(
            load_access_subject(tx, org, actor, Timestamp::now_utc()).await?,
        )),
    };
    access.permissions(org, actor)?;
    Ok((roles, employee_id, access))
}

/// Load the account, effective role/grant relationships and canonical org paths
/// once. Reuses the existing grant and hierarchy loaders, with no scope SQL.
///
/// # Errors
/// Refuses an unarmed/wrong tenant, a bypass-RLS connection or an inactive/missing
/// account. Database and Cedar compilation failures also fail closed.
pub async fn load_facts(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: Uuid,
) -> Result<DecisionFacts, KernelError> {
    load_facts_with_access(tx, org, actor, None).await
}

/// Read compositions may supply their principal's immutable access snapshot.
pub async fn load_facts_with_access(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: Uuid,
    access: Option<Arc<AccessSnapshot>>,
) -> Result<DecisionFacts, KernelError> {
    let armed: bool = sqlx::query_scalar(
        "SELECT COALESCE(current_setting('app.current_org', true) = $1, false)
            AND row_security_active('access_grants') AND row_security_active('users')
            AND row_security_active('legal_entities') AND row_security_active('workplaces')
            AND row_security_active('org_units') AND row_security_active('employees')",
    )
    .bind(org.to_string())
    .fetch_one(tx.as_mut())
    .await
    .map_err(db)?;
    if !armed {
        return Err(KernelError::forbidden("Cedar facts require tenant RLS"));
    }
    let (roles, employee_id, access) = account_facts(tx, org, actor, access).await?;
    let tenant = NodePath::tenant(org);
    let mut paths = BTreeMap::from([(
        NodeRef {
            kind: NodeKind::Tenant,
            id: *org.as_uuid(),
        },
        tenant,
    )]);
    let node = |kind, id| NodeRef { kind, id };
    let entities: Vec<(Uuid, bool)> =
        sqlx::query_as("SELECT id, voided_at IS NULL FROM legal_entities WHERE org_id = $1")
            .bind(org.as_uuid())
            .fetch_all(tx.as_mut())
            .await
            .map_err(db)?;
    let mut owned: std::collections::BTreeSet<NodeRef> = paths.keys().copied().collect();
    owned.extend(entities.iter().map(|e| node(NodeKind::LegalEntity, e.0)));
    for (id, _) in entities.into_iter().filter(|e| e.1) {
        paths.insert(
            NodeRef {
                kind: NodeKind::LegalEntity,
                id,
            },
            scope_path(org, NodeKind::LegalEntity, Some(id), Some(id)),
        );
    }
    let workplaces: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(
        "SELECT id, legal_entity_id, voided_at IS NULL FROM workplaces WHERE org_id = $1",
    )
    .bind(org.as_uuid())
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;
    owned.extend(workplaces.iter().map(|w| node(NodeKind::Workplace, w.0)));
    for (id, le, _) in workplaces.into_iter().filter(|w| w.2) {
        if !paths.contains_key(&NodeRef {
            kind: NodeKind::LegalEntity,
            id: le,
        }) {
            continue;
        }
        paths.insert(
            NodeRef {
                kind: NodeKind::Workplace,
                id,
            },
            scope_path(org, NodeKind::Workplace, Some(id), Some(le)),
        );
    }
    let mut department_placements = BTreeMap::new();
    for (id, department) in dept_paths(tx, org, None).await? {
        owned.insert(node(NodeKind::Department, id));
        let path = department.current;
        if path
            .0
            .iter()
            .any(|node| node.kind == NodeKind::Workplace && !paths.contains_key(node))
        {
            continue;
        }
        paths.insert(
            NodeRef {
                kind: NodeKind::Department,
                id,
            },
            path,
        );
        if let Some(placement) = department.placement {
            department_placements.insert(id, placement);
        }
    }
    Ok(DecisionFacts {
        access,
        paths,
        owned,
        department_placements,
        roles,
        org,
        actor,
        employee_id,
    })
}

#[path = "support_facts.rs"]
mod support_facts;
pub use support_facts::{load_operator_facts, load_support_session};
