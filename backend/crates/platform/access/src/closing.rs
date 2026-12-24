// SPDX-License-Identifier: LicenseRef-Proprietary
//! Access given on a department that closes. Every grant on it ends with it. A grant whose
//! move somebody entitled chose is made anew at the chosen place, if the day still finds the
//! access and the place as they were chosen, and the chooser still able to manage both.
//! A grant on a parent covers the department too, but was not given on it: it stays.
use console_kernel_core::{FixedClock, OrgId};
use console_platform_authz::access::{Level, NodeKind, NodePath, NodeRef};
use sqlx::{Postgres, Row, Transaction};
use std::collections::BTreeMap;
use time::{Date, OffsetDateTime, macros::offset};
use uuid::Uuid;

use crate::actor::{Actor, node_path, phase_for_write};
use crate::dto::{LineOut, ScopeIn};
use crate::error::{AccessError, AccessResult};
use crate::grant_ops::{Checked, check_inner, require_scope_edit};
use crate::grant_types::Op;
use crate::grants_store::{self as store, GrantRow};
use crate::pending::sole_admin_deadline;
use crate::roles_store::line_of;

mod settle;
pub use settle::{Outcome, Stale, last_manager, make, one_at_a_time, settle, stale};

type Tx<'a, 'b> = &'a mut Transaction<'b, Postgres>;
/// The day the department closes and the moment this is asked.
type When = (Date, OffsetDateTime);

/// What the chooser saw. The day finds the same, or the move is not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub valid_to: Option<OffsetDateTime>,
    pub role_version: i32,
    /// The chosen place and those above it; empty when the access ends.
    pub path: Vec<Uuid>,
}

/// A choice as the access rules see it now.
#[derive(Debug)]
pub struct Judged {
    pub seen: Seen,
    /// Why the chooser may not make it.
    pub refusal: Option<AccessError>,
    /// Strong access given by the only administrator waits until then.
    pub activates_at: Option<OffsetDateTime>,
}

/// A choice as it was stored.
#[derive(Debug, Clone)]
pub struct Move {
    pub grant: Uuid,
    /// `None` ends the access.
    pub to: Option<NodeRef>,
    /// Who chose it while able to manage both places.
    pub chooser: Option<Uuid>,
    pub seen: Seen,
    pub new_grant: Uuid,
    /// The wait announced at the choice.
    pub activates_at: Option<OffsetDateTime>,
}

/// Somebody deciding what becomes of the access on a closing department.
pub struct Chooser {
    actor: Actor,
    active: bool,
}

impl Chooser {
    pub async fn load(tx: Tx<'_, '_>, org: OrgId, account: Uuid) -> AccessResult<Self> {
        let active = store::account(tx, org, account)
            .await?
            .is_some_and(|(active, _)| active);
        let actor = Actor::of(tx, org, account).await?;
        Ok(Self { actor, active })
    }

    /// Whether they manage access for the whole company.
    #[must_use]
    pub fn manages_company(&self) -> bool {
        self.active && self.actor.require_access(Level::Edit).is_ok()
    }

    /// Whether they may decide what becomes of access that gives `lines`: they manage it at `from`,
    /// asked while the department stands, and could give it at `to`.
    #[must_use]
    pub fn may_decide(
        &self,
        account: Uuid,
        lines: &[LineOut],
        from: Option<&NodePath>,
        to: &NodePath,
    ) -> bool {
        self.active
            && account != self.actor.id()
            && from.is_none_or(|from| require_scope_edit(&self.actor, from).is_ok())
            && require_scope_edit(&self.actor, to).is_ok()
            && self.actor.require_holds(lines, to).is_ok()
    }

    /// Whether they manage access anywhere.
    #[must_use]
    pub fn manages_some(&self) -> bool {
        self.active && self.actor.require_some_access(Level::Edit).is_ok()
    }

    /// `closed`: the department closed already, so only the place it moves to is asked about.
    pub async fn judge(
        &self,
        tx: Tx<'_, '_>,
        grant: Uuid,
        to: Option<NodeRef>,
        closed: bool,
        when: When,
    ) -> AccessResult<Judged> {
        let org = self.actor.org();
        let row = store::grant_row(tx, org, grant, false)
            .await?
            .ok_or_else(|| AccessError::not_found("grant_not_found", "no such grant"))?;
        let path = match to {
            Some(to) => node_path(tx, org, to.kind, Some(to.id)).await?,
            None => NodePath(Vec::new()),
        };
        let seen = Seen {
            valid_to: row.valid_to,
            role_version: role_version(tx, org, &row).await?,
            path: ids(&path),
        };
        let checked = self.check(tx, &row, to, closed, when).await;
        let (refusal, activates_at) = match checked {
            Ok(activates_at) => (None, activates_at),
            Err(refusal) if refusal.is_refusal() => (Some(refusal), None),
            Err(error) => return Err(error),
        };
        Ok(Judged {
            seen,
            refusal,
            activates_at,
        })
    }

    async fn check(
        &self,
        tx: Tx<'_, '_>,
        row: &GrantRow,
        to: Option<NodeRef>,
        closed: bool,
        when: When,
    ) -> AccessResult<Option<OffsetDateTime>> {
        if !self.active {
            return Err(AccessError::access_denied());
        }
        if !closed {
            let from = match node_path(tx, self.actor.org(), row.kind, row.node_id).await {
                // As when it is ended by hand: where the place is gone, the whole company's access counts.
                Err(gone) if to.is_none() && gone.code == "scope_node_not_found" => {
                    self.actor.tenant()
                }
                from => from?,
            };
            require_scope_edit(&self.actor, &from)?;
        }
        let Some(to) = to else { return Ok(None) };
        let made = remake(tx, &self.actor, row, to, Uuid::nil(), when, None).await?;
        Ok(made.and_then(|c| c.activates_at))
    }
}

/// What each of `roles` gives now.
pub async fn lines(
    tx: Tx<'_, '_>,
    org: OrgId,
    roles: &[Uuid],
) -> AccessResult<BTreeMap<Uuid, Vec<LineOut>>> {
    let rows = sqlx::query(
        "SELECT l.role_id, l.domain, l.levels FROM access_role_lines l
           JOIN access_roles r ON r.org_id = l.org_id AND r.id = l.role_id AND r.version = l.version
          WHERE l.org_id = $1 AND l.role_id = ANY($2)",
    )
    .bind(org.as_uuid())
    .bind(roles)
    .fetch_all(tx.as_mut())
    .await?;
    let mut out: BTreeMap<Uuid, Vec<LineOut>> = BTreeMap::new();
    for row in &rows {
        let role = row.try_get("role_id")?;
        out.entry(role).or_default().push(line_of(row)?);
    }
    Ok(out)
}

fn ids(path: &NodePath) -> Vec<Uuid> {
    path.0.iter().map(|n| n.id).collect()
}

async fn role_version(tx: Tx<'_, '_>, org: OrgId, row: &GrantRow) -> AccessResult<i32> {
    Ok(store::role_head(tx, org, row.role_id)
        .await?
        .map(|(_, version)| version)
        .unwrap_or_default())
}

/// The grant `row` at another place, checked as any new grant; `None` when the account
/// already holds as much there.
/// shortcut: what it holds there may end sooner than what it moves; tell the chooser when that is met.
async fn remake(
    tx: Tx<'_, '_>,
    actor: &Actor,
    row: &GrantRow,
    to: NodeRef,
    id: Uuid,
    (day, now): When,
    announced: Option<OffsetDateTime>,
) -> AccessResult<Option<Checked>> {
    let org = actor.org();
    let phase = phase_for_write(tx, org).await?;
    let path = node_path(tx, org, to.kind, Some(to.id)).await?;
    require_open(tx, &path, day).await?;
    let opens = day.midnight().assume_offset(offset!(+9));
    let op = Op::Grant {
        grant_id: id,
        account_id: row.account_id,
        role_id: row.role_id,
        scope: ScopeIn {
            kind: to.kind.as_str().to_owned(),
            node_id: Some(to.id),
            include_descendants: true,
        },
        valid_from: row.valid_from.max(opens).max(now),
        valid_to: row.valid_to,
        effective_in_setup: row.effective_in_setup,
    };
    let deadline = sole_admin_deadline(tx, org, &FixedClock(now))
        .await?
        .map(|at| announced.unwrap_or(at))
        .filter(|at| *at > now);
    match check_inner(tx, actor, phase, now, &op, deadline).await {
        Err(e) if matches!(e.code, "grant_overlap" | "grant_target_is_ops") => Ok(None),
        checked => checked.map(Some),
    }
}

/// People may work at a place from the day it opens, so nobody gets access there before.
async fn require_open(tx: Tx<'_, '_>, path: &NodePath, day: Date) -> AccessResult<()> {
    for node in path.0.iter().filter(|n| n.kind == NodeKind::Workplace) {
        let from: Option<Date> = sqlx::query_scalar("SELECT entity_workplace_admits_from($1)")
            .bind(node.id)
            .fetch_one(tx.as_mut())
            .await?;
        if from.is_some_and(|from| day < from) {
            return Err(AccessError::conflict(
                "scope_node_not_open",
                "the workplace is not open yet",
            ));
        }
    }
    Ok(())
}

/// Tells of strong access that will wait, on the day it is chosen.
pub async fn announce(
    tx: Tx<'_, '_>,
    org: OrgId,
    (grant, by): (Uuid, Uuid),
    at: OffsetDateTime,
) -> AccessResult<()> {
    crate::pending::event(tx, org, grant, by, "access.grant.pending", at).await
}
