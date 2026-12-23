// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::asof::{membership::Membership, tree::Tree};
use console_entity_application::OrgStructureNode;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// A dated parent chain must still reach the exact workplace of the Cedar permit.
/// Keep ancestors only to draw the path. Their other children and direct staff
/// never enter the result, even if a sibling has an identical department name.
pub(super) fn restrict(
    tree: &mut Tree,
    members: &mut Vec<Membership>,
    represented: &HashMap<Uuid, Uuid>,
    pairs: &[(Uuid, Uuid)],
) -> Vec<Uuid> {
    let mut visible = HashSet::new();
    let mut permitted = HashSet::new();
    let mut workplaces = HashSet::new();
    for &(unit, workplace) in pairs {
        let Some(&site) = represented.get(&workplace) else {
            continue;
        };
        let mut path = HashSet::new();
        let mut cursor = Some(unit);
        while let Some(id) = cursor.filter(|id| path.insert(*id)) {
            let Some(node) = tree.units.get(&id) else {
                break;
            };
            if id == site {
                if id != unit {
                    visible.extend(path);
                    permitted.insert((unit, workplace));
                    workplaces.insert(workplace);
                }
                break;
            }
            if node.kind == "site" {
                break;
            }
            cursor = node.parent;
        }
    }
    tree.units.retain(|id, _| visible.contains(id));
    // An ancestor drawn only to reach a permitted department is outside the grant: no name.
    let granted: HashSet<Uuid> = permitted.iter().map(|&(unit, _)| unit).collect();
    for (id, unit) in &mut tree.units {
        if !granted.contains(id) {
            unit.name.clear();
        }
    }
    tree.children.retain(|id, children| {
        children.retain(|child| visible.contains(child));
        visible.contains(id)
    });
    members.retain(|m| {
        !m.projected
            && m.unit
                .zip(m.workplace)
                .is_some_and(|pair| permitted.contains(&pair))
    });
    workplaces.into_iter().collect()
}

/// Structure authority alone grants no person identity. Even an in-scope unit
/// can have an acting head in a sibling department or a pending mixed proposal.
pub(super) fn structural_only(row: &mut OrgStructureNode) {
    // A department grant covers no workplace or legal entity, so neither is named.
    if matches!(row.kind, "LEGAL_ENTITY" | "WORKPLACE") {
        row.name.clear();
    }
    row.head = None;
    row.heads.clear();
    row.code = None;
    row.version = None;
    row.chips.clear();
    row.workplace_kind = None;
    row.org_unit_id = None;
    for child in &mut row.children {
        structural_only(child);
    }
}
