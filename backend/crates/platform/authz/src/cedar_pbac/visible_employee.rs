// SPDX-License-Identifier: LicenseRef-Proprietary
//! One placement order for employee point decisions and directory SQL.
use super::DecisionFacts;
use crate::access::{AccessEngineError, NodeKind, NodeRef};
use console_kernel_core::OrgId;
use serde::Deserialize;
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

const PLACEMENT: [(NodeKind, &str); 3] = [
    (NodeKind::Department, "e.org_unit_id"),
    (NodeKind::Workplace, "ea.workplace_id"),
    (NodeKind::LegalEntity, "ea.legal_entity_id"),
];

#[derive(Deserialize)]
pub struct EmployeePlacement {
    pub org_unit_id: Option<Uuid>,
    pub workplace_id: Option<Uuid>,
    pub legal_entity_id: Option<Uuid>,
}

impl EmployeePlacement {
    /// A live assignment takes precedence over a conflicting department on the employee row.
    /// An unassigned employee still inherits their nearest workplace through the department.
    fn department_matches(&self, facts: &DecisionFacts) -> bool {
        let path = self
            .org_unit_id
            .and_then(|unit| facts.department_placements.get(&unit));
        [
            (NodeKind::Workplace, self.workplace_id),
            (NodeKind::LegalEntity, self.legal_entity_id),
        ]
        .into_iter()
        .all(|(kind, id)| {
            id.is_none_or(|id| {
                let node = NodeRef { kind, id };
                path.is_some_and(|p| p.0.contains(&node)) && facts.current_employee_placement(node)
            })
        })
    }

    /// Current consistent department, then assignment or unassigned workplace and entity, then tenant.
    #[must_use]
    pub fn node(&self, org: OrgId, facts: &DecisionFacts) -> NodeRef {
        let assigned = self.workplace_id.is_some() || self.legal_entity_id.is_some();
        for (kind, _) in PLACEMENT {
            let id = match kind {
                NodeKind::Department => self.org_unit_id.filter(|_| self.department_matches(facts)),
                NodeKind::Workplace => self.workplace_id,
                NodeKind::LegalEntity => self.legal_entity_id,
                NodeKind::Tenant => None,
            };
            let inherited = self
                .org_unit_id
                .filter(|_| !assigned)
                .and_then(|unit| facts.department_placements.get(&unit))
                .and_then(|path| path.0.iter().find(|node| node.kind == kind))
                .map(|node| node.id);
            for id in [id, inherited].into_iter().flatten() {
                if facts.current_employee_placement(NodeRef { kind, id }) {
                    return NodeRef { kind, id };
                }
            }
        }
        NodeRef {
            kind: NodeKind::Tenant,
            id: *org.as_uuid(),
        }
    }
}

/// Only the fact loader's Cedar decisions can construct this list filter.
#[derive(Clone)]
pub struct EmployeeVisibility {
    permitted: Option<Vec<String>>,
    current: Vec<NodeRef>,
    inherited: Vec<(Uuid, NodeRef)>,
}

impl EmployeeVisibility {
    /// Whether the reader sees the people of department `unit`.
    #[must_use]
    pub fn permits_department(&self, unit: Uuid) -> bool {
        let node = format!("{}:{unit}", NodeKind::Department.as_str());
        (self.permitted.as_ref()).is_none_or(|permitted| permitted.contains(&node))
    }

    #[must_use]
    pub fn reads_assignment(&self) -> bool {
        self.permitted.is_some()
    }

    // Mirror EmployeePlacement::department_matches without a query per person. Both the workplace
    // and entity must agree when present. Missing paths cannot make stale departments authoritative.
    fn push_department_match(&self, query: &mut QueryBuilder<Postgres>) {
        for (kind, column) in &PLACEMENT[1..] {
            let sites: std::collections::BTreeMap<_, _> = self
                .inherited
                .iter()
                .filter(|(_, node)| node.kind == *kind)
                .map(|(unit, node)| (unit.to_string(), node.id))
                .collect();
            query.push(format!(" AND ({column} IS NULL OR {column}::text = ("));
            query.push_bind(sqlx::types::Json(sites));
            query.push("::jsonb ->> e.org_unit_id::text))");
        }
    }

    /// Compose with the armed tenant floor. Requires the directory's `e` and `ea` aliases.
    pub fn push(&self, query: &mut QueryBuilder<Postgres>) {
        let Some(permitted) = &self.permitted else {
            query.push(" TRUE ");
            return;
        };
        query.push("(CASE");
        for (kind, column) in PLACEMENT {
            let current: Vec<_> = self
                .current
                .iter()
                .filter(|n| n.kind == kind)
                .map(|n| n.id)
                .collect();
            query.push(format!(" WHEN {column} = ANY("));
            query.push_bind(current);
            query.push(")");
            if kind == NodeKind::Department {
                self.push_department_match(query);
            }
            query.push(format!(" THEN '{}:' || {column}::text", kind.as_str()));
            let (units, nodes): (Vec<_>, Vec<_>) = self
                .inherited
                .iter()
                .filter(|(_, node)| node.kind == kind)
                .map(|(unit, node)| (*unit, node.id))
                .unzip();
            if !units.is_empty() {
                query.push(" WHEN ea.workplace_id IS NULL AND ea.legal_entity_id IS NULL AND e.org_unit_id = ANY(");
                query.push_bind(units.clone());
                query.push(format!(") THEN '{}:' || (", kind.as_str()));
                query.push_bind(nodes);
                query.push("::uuid[])[array_position(");
                query.push_bind(units);
                query.push(", e.org_unit_id)]::text");
            }
        }
        query.push(" ELSE 'TENANT:' || e.org_id::text END = ANY(");
        query.push_bind(permitted.clone());
        query.push("))");
    }
}

impl DecisionFacts {
    /// A department permit is useful for a linked account only at its current
    /// workplace. Keep the pair together so a stale department after a transfer
    /// cannot admit an employee assigned to a different site.
    ///
    /// # Errors
    /// A Cedar failure must abort the read.
    pub fn permitted_department_placements(
        &self,
        action: &str,
    ) -> Result<Vec<(Uuid, Uuid)>, AccessEngineError> {
        let subject = self.access.subject();
        // Outside ops, Cedar permits a node only through a grant on it or an ancestor, so a
        // department under none of the reader's grants is skipped before any Cedar call.
        let granted: Vec<NodeRef> = subject
            .grants
            .iter()
            .filter_map(|g| g.scope.node())
            .collect();
        let mut placements = Vec::new();
        for (&unit, path) in &self.department_placements {
            let department = NodeRef {
                kind: NodeKind::Department,
                id: unit,
            };
            let under_grant = subject.is_ops
                || self
                    .paths
                    .get(&department)
                    .is_some_and(|own| own.0.iter().any(|node| granted.contains(node)));
            if under_grant
                && self.authorize(action, department)?
                && let Some(site) = path.0.iter().find(|node| node.kind == NodeKind::Workplace)
            {
                placements.push((unit, site.id));
            }
        }
        Ok(placements)
    }

    /// Whether this tenant holds `node`, permitted or not: a dissolved or unplaced unit, or a
    /// voided workplace or legal entity and the units under it, are this tenant's; another
    /// tenant's node is not.
    #[must_use]
    pub fn knows(&self, node: NodeRef) -> bool {
        self.owned.contains(&node)
    }

    fn current_employee_placement(&self, node: NodeRef) -> bool {
        self.paths
            .get(&node)
            .is_some_and(|p| p.0.last().is_some_and(|n| n.kind == NodeKind::Tenant))
    }

    /// Tenant permits need no node filter; scoped reads fall past non-current placements.
    ///
    /// # Errors
    /// A Cedar evaluation failure.
    pub fn visible_employees(&self, action: &str) -> Result<EmployeeVisibility, AccessEngineError> {
        let tenant = self.paths.keys().find(|n| n.kind == NodeKind::Tenant);
        if let Some(tenant) = tenant
            && self.authorize(action, *tenant)?
        {
            return Ok(EmployeeVisibility {
                permitted: None,
                current: Vec::new(),
                inherited: Vec::new(),
            });
        }
        let mut nodes = Vec::new();
        for node in self.paths.keys() {
            if self.authorize(action, *node)? {
                nodes.push(format!("{}:{}", node.kind.as_str(), node.id));
            }
        }
        Ok(EmployeeVisibility {
            permitted: Some(nodes),
            current: self
                .paths
                .keys()
                .copied()
                .filter(|n| self.current_employee_placement(*n))
                .collect(),
            inherited: self
                .department_placements
                .iter()
                .flat_map(|(unit, path)| path.0.iter().map(move |node| (*unit, *node)))
                .filter(|(_, node)| {
                    matches!(node.kind, NodeKind::Workplace | NodeKind::LegalEntity)
                        && self.current_employee_placement(*node)
                })
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn employee_node_uses_the_most_specific_placement_including_tenant_fallback() {
        use crate::access::{AccessSnapshot, AccessSubject, NodePath};
        use console_kernel_core::TenantPhase;

        let org = OrgId::new();
        let actor = Uuid::new_v4();
        let department = Uuid::new_v4();
        let workplace = Uuid::new_v4();
        let entity = Uuid::new_v4();
        let tenant = NodeRef {
            kind: NodeKind::Tenant,
            id: *org.as_uuid(),
        };
        let subject = AccessSubject {
            org,
            account: actor,
            is_ops: false,
            phase: TenantPhase::Operating,
            grants: Vec::new(),
        };
        let mut facts = DecisionFacts {
            access: std::sync::Arc::new(AccessSnapshot::new(subject)),
            paths: [
                (NodeKind::Department, department),
                (NodeKind::Workplace, workplace),
                (NodeKind::LegalEntity, entity),
            ]
            .into_iter()
            .map(|(kind, id)| {
                let node = NodeRef { kind, id };
                (node, NodePath(vec![node, tenant]))
            })
            .collect(),
            roles: Vec::new(),
            owned: Default::default(),
            department_placements: Default::default(),
            org,
            actor,
            employee_id: None,
        };
        facts.department_placements.insert(
            department,
            NodePath(vec![
                NodeRef {
                    kind: NodeKind::Workplace,
                    id: workplace,
                },
                NodeRef {
                    kind: NodeKind::LegalEntity,
                    id: entity,
                },
                tenant,
            ]),
        );
        for (unit, site, company, kind, id) in [
            (
                Some(department),
                Some(workplace),
                Some(entity),
                NodeKind::Department,
                department,
            ),
            (
                None,
                Some(workplace),
                Some(entity),
                NodeKind::Workplace,
                workplace,
            ),
            (None, None, Some(entity), NodeKind::LegalEntity, entity),
            (None, None, None, NodeKind::Tenant, *org.as_uuid()),
        ] {
            assert_eq!(
                EmployeePlacement {
                    org_unit_id: unit,
                    workplace_id: site,
                    legal_entity_id: company
                }
                .node(org, &facts),
                NodeRef { kind, id }
            );
        }
        facts.department_placements.clear();
        let placement = EmployeePlacement {
            org_unit_id: Some(department),
            workplace_id: Some(workplace),
            legal_entity_id: Some(entity),
        };
        facts.paths.insert(
            NodeRef {
                kind: NodeKind::Department,
                id: department,
            },
            NodePath(vec![NodeRef {
                kind: NodeKind::Department,
                id: department,
            }]),
        );
        assert_eq!(
            placement.node(org, &facts),
            NodeRef {
                kind: NodeKind::Workplace,
                id: workplace
            }
        );
        facts.paths.remove(&NodeRef {
            kind: NodeKind::Workplace,
            id: workplace,
        });
        assert_eq!(
            placement.node(org, &facts),
            NodeRef {
                kind: NodeKind::LegalEntity,
                id: entity
            }
        );
        facts.paths.remove(&NodeRef {
            kind: NodeKind::LegalEntity,
            id: entity,
        });
        assert_eq!(placement.node(org, &facts), tenant);

        let workplace_node = NodeRef {
            kind: NodeKind::Workplace,
            id: workplace,
        };
        let entity_node = NodeRef {
            kind: NodeKind::LegalEntity,
            id: entity,
        };
        let chain = NodePath(vec![workplace_node, entity_node, tenant]);
        facts.paths.insert(workplace_node, chain.clone());
        facts
            .paths
            .insert(entity_node, NodePath(vec![entity_node, tenant]));
        facts.department_placements.insert(department, chain);
        let unassigned = EmployeePlacement {
            org_unit_id: Some(department),
            workplace_id: None,
            legal_entity_id: None,
        };
        assert_eq!(unassigned.node(org, &facts), workplace_node);
        let assigned = Uuid::new_v4();
        let assigned_node = NodeRef {
            kind: NodeKind::Workplace,
            id: assigned,
        };
        facts.paths.insert(
            assigned_node,
            NodePath(vec![assigned_node, entity_node, tenant]),
        );
        // The original department is still active. Its direct grant must not follow the transfer.
        let unit = NodeRef {
            kind: NodeKind::Department,
            id: department,
        };
        facts.paths.insert(
            unit,
            NodePath(vec![unit, workplace_node, entity_node, tenant]),
        );
        assert_eq!(
            EmployeePlacement {
                workplace_id: Some(assigned),
                ..unassigned
            }
            .node(org, &facts),
            assigned_node
        );
        facts.paths.remove(&unit);
        facts.paths.remove(&workplace_node);
        assert_eq!(unassigned.node(org, &facts), entity_node);
        facts.paths.remove(&entity_node);
        assert_eq!(unassigned.node(org, &facts), tenant);
    }

    /// A department reader's search decides only the departments under its grants,
    /// however many the tenant has.
    #[test]
    fn department_placements_decide_only_departments_under_a_grant() {
        use crate::access::catalog::{Domain, Level, normalize_levels};
        use crate::access::{AccessSnapshot, AccessSubject, HeldGrant, NodePath, RoleLine};
        use console_kernel_core::{BranchScope, TenantPhase};

        let org = OrgId::new();
        let n = |kind, id| NodeRef { kind, id };
        let tenant = n(NodeKind::Tenant, *org.as_uuid());
        let entity = n(NodeKind::LegalEntity, Uuid::new_v4());
        let (site, other_site) = (Uuid::new_v4(), Uuid::new_v4());
        let (granted, child) = (Uuid::new_v4(), Uuid::new_v4());
        let wp = |id| NodePath(vec![n(NodeKind::Workplace, id), entity, tenant]);
        let mut placements = std::collections::BTreeMap::new();
        let mut paths = std::collections::BTreeMap::new();
        let mut department = |id, parents: Vec<NodeRef>, workplace: Uuid| {
            let mut path = vec![n(NodeKind::Department, id)];
            path.extend(parents);
            path.extend(wp(workplace).0);
            paths.insert(n(NodeKind::Department, id), NodePath(path));
            placements.insert(id, wp(workplace));
        };
        department(granted, Vec::new(), site);
        department(child, vec![n(NodeKind::Department, granted)], site);
        for _ in 0..8 {
            department(Uuid::new_v4(), Vec::new(), other_site);
        }
        let grant = HeldGrant {
            grant_id: Uuid::new_v4(),
            role_id: Uuid::new_v4(),
            role_version: 1,
            lines: vec![RoleLine {
                domain: Domain::HrBasic,
                levels: normalize_levels(Domain::HrBasic, &[Level::View]).unwrap(),
            }],
            scope: paths[&n(NodeKind::Department, granted)].clone(),
            branches: BranchScope::Branches(Default::default()),
        };
        let actor = Uuid::new_v4();
        let facts = DecisionFacts {
            access: std::sync::Arc::new(AccessSnapshot::new(AccessSubject {
                org,
                account: actor,
                is_ops: false,
                phase: TenantPhase::Operating,
                grants: vec![grant],
            })),
            owned: Default::default(),
            paths,
            department_placements: placements,
            roles: Vec::new(),
            org,
            actor,
            employee_id: None,
        };
        super::super::DECISIONS.set(0);
        let mut permitted = facts
            .permitted_department_placements(crate::Feature::EmployeeDirectoryRead.as_str())
            .unwrap();
        permitted.sort_unstable();
        let mut expected = vec![(granted, site), (child, site)];
        expected.sort_unstable();
        assert_eq!(permitted, expected);
        assert_eq!(super::super::DECISIONS.get(), 2);
    }
}
