// SPDX-License-Identifier: LicenseRef-Proprietary
//! What says who may decide on access and where it can go: the departments, the places they are
//! in and what each role gives, read once for however many changes are looked at.
use super::{GrantOn, access_error};
use crate::*;
use console_platform_access::LineOut;
use console_platform_access::closing::{Chooser, lines};
use console_platform_authz::access::{NodeKind, NodePath, NodeRef, dept_paths_of};
use std::collections::BTreeSet;

pub(super) struct Standing {
    heads: BTreeMap<Uuid, UnitHead>,
    paths: BTreeMap<Uuid, NodePath>,
    lines: BTreeMap<Uuid, Vec<LineOut>>,
}

impl Standing {
    /// For `asked`: what each change proposes and the access it is asked about.
    pub(super) async fn load(
        tx: Tx<'_, '_>,
        org: OrgId,
        asked: &[(&[OrgProposalOp], &[GrantOn])],
    ) -> Result<Self, PgOrgChangeError> {
        let mut out = Self {
            heads: BTreeMap::new(),
            paths: BTreeMap::new(),
            lines: BTreeMap::new(),
        };
        if asked.iter().all(|(_, grants)| grants.is_empty()) {
            return Ok(out);
        }
        let rows = sqlx::query(latest_revision_sql!(""));
        for row in rows.fetch_all(tx.as_mut()).await? {
            out.heads
                .extend(unit_head_from_row(&row)?.map(|head| (head.id, head)));
        }
        let (mut units, mut roles) = (BTreeSet::new(), BTreeSet::new());
        for (proposal, grants) in asked {
            roles.extend(grants.iter().map(|g| g.role));
            for unit in grants.iter().map(|g| g.unit).collect::<BTreeSet<_>>() {
                units.insert(unit);
                units.extend(out.goes_to(proposal, unit));
            }
        }
        let units: Vec<Uuid> = units.into_iter().collect();
        out.paths = dept_paths_of(tx, org, &units).await?;
        let roles: Vec<Uuid> = roles.into_iter().collect();
        out.lines = lines(tx, org, &roles).await.map_err(access_error)?;
        Ok(out)
    }

    pub(super) fn name(&self, unit: Uuid) -> String {
        self.heads
            .get(&unit)
            .map(|h| h.name.clone())
            .unwrap_or_default()
    }

    /// The department the people of `unit` go to when that is one, else the nearest above it;
    /// one that stands and stays.
    fn goes_to(&self, proposal: &[OrgProposalOp], unit: Uuid) -> Option<Uuid> {
        let closing = dissolved(proposal);
        let above = |id: Uuid| self.heads.get(&id).and_then(|h| h.parent_id);
        let mut next = successor(proposal, unit).or_else(|| above(unit));
        let mut seen = BTreeSet::new();
        while let Some(at) = next.filter(|at| seen.insert(*at)) {
            if !closing.contains(&at) && self.heads.get(&at).is_some_and(|h| !h.dissolved) {
                return Some(at);
            }
            next = above(at);
        }
        None
    }

    /// The places of `unit` up to the company; `None` when it is in no workplace.
    fn chain(&self, unit: Uuid) -> Option<&NodePath> {
        let path = self.paths.get(&unit)?;
        let ends = path.0.last().map(|n| n.kind);
        (ends == Some(NodeKind::Tenant)).then_some(path)
    }

    /// Where access on `unit` can go; `None` right under the company.
    fn place(&self, proposal: &[OrgProposalOp], unit: Uuid) -> Option<&NodePath> {
        let path = self.chain(self.goes_to(proposal, unit)?)?;
        path.node()
            .is_some_and(|n| n.kind != NodeKind::Tenant)
            .then_some(path)
    }

    pub(super) fn suggested(&self, proposal: &[OrgProposalOp], unit: Uuid) -> Option<NodeRef> {
        self.place(proposal, unit)?.node()
    }

    /// Whether `chooser` may decide what becomes of `grant`, judged by the suggested place;
    /// without one, whoever manages access for the whole company. `closed`: the department is.
    pub(super) fn entitled(
        &self,
        chooser: &Chooser,
        proposal: &[OrgProposalOp],
        grant: &GrantOn,
        closed: bool,
    ) -> bool {
        let from = self.chain(grant.unit).filter(|_| !closed);
        match self.place(proposal, grant.unit) {
            Some(to) if closed || from.is_some() => {
                let lines = self.lines.get(&grant.role).map_or(&[][..], Vec::as_slice);
                chooser.may_decide(grant.account, lines, from, to)
            }
            _ => chooser.manages_company(),
        }
    }
}

fn successor(proposal: &[OrgProposalOp], unit: Uuid) -> Option<Uuid> {
    let mut goes = BTreeSet::new();
    for op in proposal {
        match op {
            OrgProposalOp::DissolveOrgUnit {
                org_unit_id,
                merged_into: Some(into),
            } if *org_unit_id == unit => return Some(*into),
            OrgProposalOp::ReassignOrgUnit {
                from_org_unit,
                to_org_unit,
                ..
            } if Uuid::parse_str(from_org_unit.trim()).ok() == Some(unit) => {
                goes.extend(Uuid::parse_str(to_org_unit.trim()).ok());
            }
            _ => {}
        }
    }
    goes.pop_first().filter(|_| goes.is_empty())
}
