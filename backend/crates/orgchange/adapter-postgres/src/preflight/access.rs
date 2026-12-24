// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which access grants a change ends or points at other people. A grant on a department is
//! never handed to its successor: the grant ends with the department, and people who move are
//! covered by the grants on where they go.
use crate::*;
use console_platform_authz::access::{NodeKind, NodeRef, dept_path};
use std::collections::BTreeSet;

pub(crate) const ACCESS_ENDS: &str = "ACCESS_ENDS";
const ACCESS_SCOPE: &str = "ACCESS_SCOPE";

pub(crate) fn dissolved(proposal: &[OrgProposalOp]) -> BTreeSet<Uuid> {
    proposal
        .iter()
        .filter_map(|op| match op {
            OrgProposalOp::DissolveOrgUnit { org_unit_id, .. } => Some(*org_unit_id),
            _ => None,
        })
        .collect()
}

/// How many grants in force on `on` end with the departments `proposal` dissolves; `None`
/// when it dissolves none.
pub(crate) async fn access_ending(
    tx: Tx<'_, '_>,
    proposal: &[OrgProposalOp],
    on: Date,
) -> Result<Option<i64>, PgOrgChangeError> {
    let units = dissolved(proposal);
    if units.is_empty() {
        return Ok(None);
    }
    let nodes = units
        .into_iter()
        .map(|id| NodeRef {
            kind: NodeKind::Department,
            id,
        })
        .collect();
    Ok(Some(grants_on(tx, &nodes, on).await?))
}

/// The grants in force on `on`, of active accounts, given on one of `nodes`.
async fn grants_on(
    tx: Tx<'_, '_>,
    nodes: &BTreeSet<NodeRef>,
    on: Date,
) -> Result<i64, PgOrgChangeError> {
    let (kinds, ids): (Vec<_>, Vec<_>) = nodes.iter().map(|n| (n.kind.as_str(), n.id)).unzip();
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM access_grants g \
         JOIN access_roles r ON r.org_id = g.org_id AND r.id = g.role_id AND r.status = 'ACTIVE' \
         JOIN users u ON u.org_id = g.org_id AND u.id = g.account_id AND u.is_active \
         WHERE g.status = 'ACTIVE' AND g.include_descendants \
           AND (g.valid_from AT TIME ZONE 'Asia/Seoul')::date <= $3 \
           AND (g.valid_to IS NULL OR (g.valid_to AT TIME ZONE 'Asia/Seoul')::date > $3) \
           AND (g.scope_kind, COALESCE(g.org_unit_id, g.workplace_id, g.legal_entity_id)) \
               IN (SELECT n.kind, n.id FROM unnest($1::text[], $2::uuid[]) AS n(kind, id))",
    )
    .bind(kinds)
    .bind(ids)
    .bind(on)
    .fetch_one(tx.as_mut())
    .await?)
}

/// Each unit's chain up to the tenant, read before and after the rehearsal.
pub(crate) type Reach = BTreeMap<Uuid, BTreeSet<NodeRef>>;

pub(crate) async fn reach_of(
    tx: Tx<'_, '_>,
    org: OrgId,
    units: &BTreeSet<Uuid>,
) -> Result<Reach, PgOrgChangeError> {
    let mut out = Reach::new();
    for unit in units {
        out.insert(
            *unit,
            dept_path(tx, org, *unit).await?.0.into_iter().collect(),
        );
    }
    Ok(out)
}

/// The grants that cover other people or departments once `moves` (from, to) have happened,
/// those that end with a dissolved department included.
pub(crate) async fn access_scope(
    tx: Tx<'_, '_>,
    (before, after): (&Reach, &Reach),
    moves: &BTreeSet<(Uuid, Uuid)>,
    dissolved: &BTreeSet<Uuid>,
    on: Date,
) -> Result<PreflightEffect, PgOrgChangeError> {
    let mut nodes: BTreeSet<NodeRef> = dissolved
        .iter()
        .map(|id| NodeRef {
            kind: NodeKind::Department,
            id: *id,
        })
        .collect();
    for (from, to) in moves {
        if let (Some(from), Some(to)) = (before.get(from), after.get(to)) {
            nodes.extend(from.symmetric_difference(to));
        }
    }
    Ok(PreflightEffect {
        code: ACCESS_SCOPE.to_owned(),
        count: grants_on(tx, &nodes, on).await?,
    })
}
