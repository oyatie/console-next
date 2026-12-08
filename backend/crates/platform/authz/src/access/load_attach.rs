// SPDX-License-Identifier: LicenseRef-Proprietary
use std::collections::{BTreeMap, BTreeSet};

use console_kernel_core::{BranchId, BranchScope, KernelError, OrgId};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::catalog::{Domain, Level};
use super::load::db;
use super::model::{HeldGrant, NodeKind, RoleLine};

pub(super) async fn attach_lines(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    held: &mut [HeldGrant],
) -> Result<(), KernelError> {
    if held.is_empty() {
        return Ok(());
    }
    let roles: Vec<Uuid> = held.iter().map(|g| g.role_id).collect();
    let rows = sqlx::query(
        "SELECT role_id, version, domain, levels FROM access_role_lines
          WHERE org_id = $1 AND role_id = ANY($2) ORDER BY domain",
    )
    .bind(org.as_uuid())
    .bind(&roles)
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;
    let mut by_version: BTreeMap<(Uuid, i32), Vec<RoleLine>> = BTreeMap::new();
    for row in rows {
        let domain: String = row.try_get("domain").map_err(db)?;
        let levels: Vec<String> = row.try_get("levels").map_err(db)?;
        // An unknown stored value drops the line (never widens).
        let Ok(domain) = Domain::parse(&domain) else {
            continue;
        };
        let levels: Vec<Level> = levels.iter().filter_map(|l| Level::parse(l).ok()).collect();
        by_version
            .entry((
                row.try_get("role_id").map_err(db)?,
                row.try_get("version").map_err(db)?,
            ))
            .or_default()
            .push(RoleLine { domain, levels });
    }
    for grant in held {
        grant.lines = by_version
            .get(&(grant.role_id, grant.role_version))
            .cloned()
            .unwrap_or_default();
    }
    Ok(())
}

pub(super) async fn attach_entity_branches(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    held: &mut [HeldGrant],
) -> Result<(), KernelError> {
    let entities: Vec<Uuid> = held
        .iter()
        .filter(|g| {
            g.scope
                .node()
                .is_some_and(|n| n.kind == NodeKind::LegalEntity)
        })
        .filter_map(|g| g.scope.node().map(|n| n.id))
        .collect();
    if entities.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query(
        "SELECT legal_entity_id, default_branch_id FROM workplaces
          WHERE org_id = $1 AND legal_entity_id = ANY($2)
            AND voided_at IS NULL AND default_branch_id IS NOT NULL",
    )
    .bind(org.as_uuid())
    .bind(&entities)
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;
    let mut by_entity: BTreeMap<Uuid, BTreeSet<BranchId>> = BTreeMap::new();
    for row in rows {
        by_entity
            .entry(row.try_get("legal_entity_id").map_err(db)?)
            .or_default()
            .insert(BranchId::from_uuid(
                row.try_get("default_branch_id").map_err(db)?,
            ));
    }
    for grant in held {
        if let Some(node) = grant
            .scope
            .node()
            .filter(|n| n.kind == NodeKind::LegalEntity)
        {
            grant.branches =
                BranchScope::Branches(by_entity.get(&node.id).cloned().unwrap_or_default());
        }
    }
    Ok(())
}
