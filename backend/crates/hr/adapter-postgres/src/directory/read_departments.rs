// SPDX-License-Identifier: LicenseRef-Proprietary
//! The departments of the employee list with their people, each counted with the units under it, so
//! a count is what choosing that department lists. A department outside the reader's range is not
//! named, though its people under a department inside it are counted there.

use std::collections::{BTreeMap, BTreeSet};

use console_kernel_core::OrgId;
use serde::Serialize;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::HrError;
use crate::directory::read_filters::EmployeeListFilters;

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct DepartmentCount {
    pub id: Uuid,
    pub name: String,
    /// The nearest department above it that is also answered; null directly under a workplace.
    pub parent_id: Option<Uuid>,
    /// Where it sits today.
    pub legal_entity_id: Option<Uuid>,
    pub workplace_id: Option<Uuid>,
    pub count: i64,
}

/// As deep as the list follows a department's subtree.
const DEPTH: usize = 64;

#[derive(sqlx::FromRow)]
struct Unit {
    id: Uuid,
    name: Option<String>,
    parent: Option<Uuid>,
    department: bool,
    legal_entity_id: Option<Uuid>,
    workplace_id: Option<Uuid>,
}

/// `direct`: the people of each unit id, without those under it.
pub(crate) async fn departments(
    tx: &mut Transaction<'_, Postgres>,
    filters: &EmployeeListFilters,
    org: OrgId,
    direct: &[(Option<String>, i64)],
) -> Result<Vec<DepartmentCount>, HrError> {
    let units: Vec<Unit> = sqlx::query_as(
        "SELECT h.id, h.name, h.parent, COALESCE(h.kind IN ('department', 'team'), false) AS department, \
                w.legal_entity_id, w.workplace_id \
         FROM (SELECT DISTINCT ON (org_unit_id) org_unit_id AS id, attributes->>'name' AS name, \
                      attributes->>'kind' AS kind, NULLIF(attributes->>'parent_id', '')::uuid AS parent \
               FROM org_unit_revisions ORDER BY org_unit_id, version DESC) h \
         LEFT JOIN placement_unit_workplaces($1) w ON w.org_unit_id = h.id",
    )
    .bind(*org.as_uuid())
    .fetch_all(tx.as_mut())
    .await?;
    let visible = filters.visibility.as_ref();
    let named = |unit: Uuid| visible.is_none_or(|visible| visible.permits_department(unit));
    // Without decided visibility an empty department could be anybody's.
    let chosen = visible.and(filters.org_unit_id);
    Ok(rolled_up(units, direct, chosen, named))
}

fn rolled_up(
    units: Vec<Unit>,
    direct: &[(Option<String>, i64)],
    chosen: Option<Uuid>,
    named: impl Fn(Uuid) -> bool,
) -> Vec<DepartmentCount> {
    let parents: BTreeMap<Uuid, Option<Uuid>> = units.iter().map(|u| (u.id, u.parent)).collect();
    let above = |unit: Uuid| {
        std::iter::successors(Some(unit), |at| parents.get(at).copied().flatten()).take(DEPTH)
    };
    let mut counts = BTreeMap::<Uuid, i64>::new();
    for (unit, count) in direct {
        let Some(unit) = unit.as_deref().and_then(|id| Uuid::parse_str(id).ok()) else {
            continue;
        };
        for at in above(unit).collect::<BTreeSet<_>>() {
            *counts.entry(at).or_default() += count;
        }
    }
    // The chosen department stays, so that it can be seen and left when a filter empties it.
    let listed = |unit: &Unit| {
        let people = counts.get(&unit.id).copied().unwrap_or(0) > 0;
        unit.department && named(unit.id) && (people || chosen == Some(unit.id))
    };
    let shown: BTreeSet<Uuid> = units.iter().filter(|u| listed(u)).map(|u| u.id).collect();
    let mut out: Vec<_> = (units.into_iter())
        .filter(|unit| shown.contains(&unit.id))
        .filter_map(|unit| {
            Some(DepartmentCount {
                id: unit.id,
                name: unit.name?,
                parent_id: above(unit.id)
                    .skip(1)
                    .find(|at| *at != unit.id && shown.contains(at)),
                legal_entity_id: unit.legal_entity_id,
                workplace_id: unit.workplace_id,
                count: counts.get(&unit.id).copied().unwrap_or(0),
            })
        })
        .collect();
    out.sort_by(|a, b| (&a.name, a.id).cmp(&(&b.name, b.id)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(id: u128, parent: u128, department: bool) -> Unit {
        Unit {
            id: Uuid::from_u128(id),
            name: Some(format!("U{id}")),
            parent: (parent > 0).then(|| Uuid::from_u128(parent)),
            department,
            legal_entity_id: None,
            workplace_id: Some(Uuid::from_u128(1)),
        }
    }
    /// 1 is a workplace's unit, 2 a division under it, 3 and 4 its teams, 5 a team of 3.
    fn tree() -> Vec<Unit> {
        vec![
            unit(1, 0, false),
            unit(2, 1, true),
            unit(3, 2, true),
            unit(4, 2, true),
            unit(5, 3, true),
        ]
    }
    fn people(of: &[(u128, i64)]) -> Vec<(Option<String>, i64)> {
        (of.iter())
            .map(|(id, n)| (Some(Uuid::from_u128(*id).to_string()), *n))
            .collect()
    }
    fn read(out: &[DepartmentCount]) -> Vec<(u128, u128, i64)> {
        (out.iter())
            .map(|d| {
                (
                    d.id.as_u128(),
                    d.parent_id.map_or(0, |p| p.as_u128()),
                    d.count,
                )
            })
            .collect()
    }

    #[test]
    fn a_department_counts_everybody_under_it_and_an_empty_one_is_left_out() {
        let mut direct = people(&[(1, 9), (2, 1), (3, 2), (5, 4)]);
        direct.push((None, 7));
        direct.push((Some("Sales".into()), 3));
        let out = rolled_up(tree(), &direct, None, |_| true);
        assert_eq!(read(&out), [(2, 0, 7), (3, 2, 6), (5, 3, 4)]);
        let chosen = rolled_up(tree(), &direct, Some(Uuid::from_u128(4)), |_| true);
        assert_eq!(read(&chosen), [(2, 0, 7), (3, 2, 6), (4, 2, 0), (5, 3, 4)]);
    }

    #[test]
    fn a_department_outside_the_range_is_not_named() {
        let in_range = |id: Uuid| [3, 5].contains(&id.as_u128());
        let out = rolled_up(tree(), &people(&[(3, 2), (5, 4)]), None, in_range);
        assert_eq!(read(&out), [(3, 0, 6), (5, 3, 4)]);
    }

    #[test]
    fn a_circle_of_parents_ends() {
        let units = vec![unit(2, 3, true), unit(3, 2, true)];
        let out = rolled_up(units, &people(&[(2, 1)]), None, |_| true);
        assert_eq!(read(&out), [(2, 3, 1), (3, 2, 1)]);
    }
}
