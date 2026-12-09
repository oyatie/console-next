// SPDX-License-Identifier: LicenseRef-Proprietary
use std::collections::BTreeMap;

use console_kernel_core::{KernelError, OrgId};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::catalog::{Domain, Level};
use super::load::db;
use super::model::{HeldGrant, RoleLine};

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
