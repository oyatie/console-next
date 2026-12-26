// SPDX-License-Identifier: LicenseRef-Proprietary
use std::collections::BTreeMap;

use console_kernel_core::{KernelError, OrgId};
use sqlx::{Postgres, Row, Transaction, postgres::PgRow};
use uuid::Uuid;

use super::load::{db, scope_path};
use super::model::{NodeKind, NodePath, NodeRef};

/// The chain of a department: itself and its parent departments up to the workplace it sits
/// in (the nearest unit with an open placement on a live workplace), then that
/// legal entity and the tenant. A dissolved department, or one under no workplace, yields a
/// chain without the tenant: the grant still compiles, and the engine refuses
/// every decision on it (GR-27, fail closed).
///
/// # Errors
/// Internal on a query failure.
pub async fn dept_path(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    unit: Uuid,
) -> Result<NodePath, KernelError> {
    let mut paths = dept_paths_of(tx, org, &[unit]).await?;
    Ok(paths.remove(&unit).unwrap_or(NodePath(Vec::new())))
}

/// [`dept_path`] of each of `units`, in one read.
///
/// # Errors
/// Internal on a query failure.
pub async fn dept_paths_of(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    units: &[Uuid],
) -> Result<BTreeMap<Uuid, NodePath>, KernelError> {
    let paths = dept_paths_for(tx, org, Some(units)).await?;
    Ok(paths.into_iter().map(|(id, d)| (id, d.current)).collect())
}

pub(crate) struct DepartmentPath {
    pub current: NodePath,
    pub placement: Option<NodePath>,
}

/// The same canonical chains in one query; `None` loads every department.
pub(crate) async fn dept_paths(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    unit: Option<Uuid>,
) -> Result<BTreeMap<Uuid, DepartmentPath>, KernelError> {
    match unit {
        Some(id) => dept_paths_for(tx, org, Some(&[id])).await,
        None => dept_paths_for(tx, org, None).await,
    }
}

/// Canonical chains for the requested departments (`None` loads every department).
/// Returns an empty map without hitting the database when given an empty slice.
pub(crate) async fn dept_paths_for(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    units: Option<&[Uuid]>,
) -> Result<BTreeMap<Uuid, DepartmentPath>, KernelError> {
    if units.is_some_and(<[Uuid]>::is_empty) {
        return Ok(BTreeMap::new());
    }
    let rows = sqlx::query(
        "WITH RECURSIVE heads AS (SELECT DISTINCT ON (org_unit_id) org_unit_id, attributes \
            FROM org_unit_revisions WHERE org_id = $1 ORDER BY org_unit_id, version DESC), \
         up AS (SELECT org_unit_id AS root, org_unit_id, attributes, 0 AS depth FROM heads WHERE ($2::uuid[] IS NULL OR org_unit_id = ANY($2)) \
            UNION ALL SELECT u.root, h.org_unit_id, h.attributes, u.depth + 1 FROM heads h \
            JOIN up u ON h.org_unit_id::text = u.attributes->>'parent_id' WHERE u.depth < 64) \
         SELECT up.root, up.org_unit_id, up.attributes->>'status' = 'dissolved' AS dissolved, \
                p.workplace_id, COALESCE(p.represents_workplace, false) AS represents, w.legal_entity_id \
           FROM up LEFT JOIN org_unit_placements p ON p.org_id = $1 AND p.org_unit_id = up.org_unit_id \
                AND p.valid_to IS NULL AND p.workplace_id IS NOT NULL \
           LEFT JOIN workplaces w ON w.org_id = $1 AND w.id = p.workplace_id AND w.voided_at IS NULL \
          ORDER BY up.root, up.depth",
    )
    .bind(org.as_uuid())
    .bind(units)
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;
    let mut grouped: BTreeMap<Uuid, Vec<PgRow>> = BTreeMap::new();
    for row in rows {
        grouped
            .entry(row.try_get("root").map_err(db)?)
            .or_default()
            .push(row);
    }
    grouped
        .into_iter()
        .map(|(id, rows)| Ok((id, path_from_rows(&rows, org)?)))
        .collect()
}

fn path_from_rows(rows: &[PgRow], org: OrgId) -> Result<DepartmentPath, KernelError> {
    let mut path = Vec::new();
    let mut dissolved_root = None;
    let mut placement = None;
    for (i, row) in rows.iter().enumerate() {
        let id: Uuid = row.try_get("org_unit_id").map_err(db)?;
        let dissolved: Option<bool> = row.try_get("dissolved").map_err(db)?;
        if i == 0 && dissolved == Some(true) {
            // Keep the placement for employees without reviving this department's grants.
            dissolved_root = Some(NodeRef {
                kind: NodeKind::Department,
                id,
            });
        }
        let wp: Option<Uuid> = row.try_get("workplace_id").map_err(db)?;
        let le: Option<Uuid> = row.try_get("legal_entity_id").map_err(db)?;
        let represents: bool = row.try_get("represents").map_err(db)?;
        if !(represents && wp.is_some()) {
            path.push(NodeRef {
                kind: NodeKind::Department,
                id,
            });
        }
        if let (Some(wp), Some(le)) = (wp, le) {
            let resolved = scope_path(org, NodeKind::Workplace, Some(wp), Some(le));
            path.extend(resolved.0.iter().copied());
            placement = Some(resolved);
            break;
        }
    }
    Ok(DepartmentPath {
        current: dissolved_root.map_or(NodePath(path), |node| NodePath(vec![node])),
        placement,
    })
}
