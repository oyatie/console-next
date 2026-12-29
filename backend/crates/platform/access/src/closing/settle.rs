// SPDX-License-Identifier: LicenseRef-Proprietary
//! The day the department closes: which moves still hold, and what becomes of each grant.
use std::collections::BTreeMap;

use console_kernel_core::{OrgId, TenantPhase};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Chooser, Move, Seen, Tx, When, remake};
use crate::actor::phase_for_write;
use crate::error::{AccessError, AccessResult};
use crate::grants_store::{self as store, GrantRow, NewGrant};
use crate::roles_store::lines_of;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Ended(Option<&'static str>),
    /// The grant made; `None` when the account already held as much there.
    Moved(Option<Uuid>),
    /// Waits for somebody who manages access.
    NotMoved(&'static str),
}

/// Moves that no longer hold, and why.
pub type Stale = BTreeMap<Uuid, &'static str>;

/// Which `moves` no longer hold, asked while the departments still stand.
pub async fn stale(tx: Tx<'_, '_>, org: OrgId, moves: &[Move], when: When) -> AccessResult<Stale> {
    let mut out = Stale::new();
    for m in moves.iter().filter(|m| m.to.is_some()) {
        let code = match why_stale(tx, org, m, when).await {
            Ok(code) => code,
            Err(refusal) if refusal.is_refusal() => Some(refusal.code),
            Err(error) => return Err(error),
        };
        if let Some(code) = code {
            out.insert(m.grant, code);
        }
    }
    Ok(out)
}

async fn why_stale(
    tx: Tx<'_, '_>,
    org: OrgId,
    m: &Move,
    when: When,
) -> AccessResult<Option<&'static str>> {
    let Some(chooser) = m.chooser else {
        return Ok(Some("access_denied"));
    };
    let now = Chooser::load(tx, org, chooser)
        .await?
        .judge(tx, m.grant, m.to, false, when)
        .await?;
    if now.seen.path != m.seen.path {
        return Ok(Some("place_moved"));
    }
    if !same_access(tx, org, m, &now.seen).await? {
        return Ok(Some("access_changed"));
    }
    Ok(now.refusal.map(|refusal| refusal.code))
}

/// Renaming a role makes a new version of it, but gives no other access.
async fn same_access(tx: Tx<'_, '_>, org: OrgId, m: &Move, now: &Seen) -> AccessResult<bool> {
    if m.seen.valid_to != now.valid_to {
        return Ok(false);
    }
    if m.seen.role_version == now.role_version {
        return Ok(true);
    }
    let Some(row) = store::grant_row(tx, org, m.grant, false).await? else {
        return Ok(false);
    };
    let seen = lines_of(tx, org, row.role_id, m.seen.role_version).await?;
    Ok(seen == lines_of(tx, org, row.role_id, now.role_version).await?)
}

/// Ends every grant on `units`, which the caller just closed, and makes the moves that still
/// hold. Answers what became of each.
pub async fn settle(
    tx: Tx<'_, '_>,
    org: OrgId,
    by: Uuid,
    units: &[Uuid],
    (moves, stale): (&[Move], &Stale),
    note: &str,
    when: When,
) -> AccessResult<BTreeMap<Uuid, Outcome>> {
    let mut out = BTreeMap::new();
    for row in lock_live(tx, org, units, moves, when.1).await? {
        end(tx, org, row.id, by).await?;
        let chosen = moves.iter().find(|m| m.grant == row.id);
        let outcome = match (gone(tx, org, &row).await?, chosen) {
            (Some(why), _) => Outcome::Ended(Some(why)),
            (None, None) => Outcome::NotMoved("undecided"),
            (None, Some(Move { to: None, .. })) => Outcome::Ended(None),
            (None, Some(m)) => match stale.get(&m.grant) {
                Some(why) => Outcome::NotMoved(why),
                None => make(tx, org, m, note, when).await?,
            },
        };
        out.insert(row.id, outcome);
    }
    for m in moves {
        out.entry(m.grant)
            .or_insert(Outcome::Ended(Some("grant_ended")));
    }
    Ok(out)
}

/// The live grants on `units`, their accounts locked first as every other writer does.
async fn lock_live(
    tx: Tx<'_, '_>,
    org: OrgId,
    units: &[Uuid],
    moves: &[Move],
    now: OffsetDateTime,
) -> AccessResult<Vec<GrantRow>> {
    let choosers: Vec<Uuid> = moves.iter().filter_map(|m| m.chooser).collect();
    sqlx::query(
        "SELECT id FROM users WHERE org_id = $1 AND (id = ANY($3) OR id IN
           (SELECT account_id FROM access_grants WHERE org_id = $1 AND org_unit_id = ANY($2)))
          ORDER BY id FOR SHARE",
    )
    .bind(org.as_uuid())
    .bind(units)
    .bind(choosers)
    .execute(tx.as_mut())
    .await?;
    let live: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM access_grants
          WHERE org_id = $1 AND scope_kind = 'DEPARTMENT' AND org_unit_id = ANY($2)
            AND status IN ('ACTIVE', 'PENDING') AND (valid_to IS NULL OR valid_to > $3)
          ORDER BY id FOR UPDATE",
    )
    .bind(org.as_uuid())
    .bind(units)
    .bind(now)
    .fetch_all(tx.as_mut())
    .await?;
    let mut rows = Vec::with_capacity(live.len());
    for id in live {
        rows.extend(store::grant_row(tx, org, id, false).await?);
    }
    Ok(rows)
}

async fn end(tx: Tx<'_, '_>, org: OrgId, grant: Uuid, by: Uuid) -> AccessResult<()> {
    act_as(tx, by).await?;
    store::revoke(tx, org, grant, by).await
}

/// Who the grant ledger names for the writes that follow.
async fn act_as(tx: Tx<'_, '_>, account: Uuid) -> AccessResult<()> {
    sqlx::query("SELECT set_config('app.current_actor', $1, true)")
        .bind(account.to_string())
        .execute(tx.as_mut())
        .await?;
    Ok(())
}

/// Why nobody needs the access any more.
async fn gone(tx: Tx<'_, '_>, org: OrgId, row: &GrantRow) -> AccessResult<Option<&'static str>> {
    let role = store::role_head(tx, org, row.role_id).await?;
    Ok(match store::account(tx, org, row.account_id).await? {
        None | Some((false, _)) => Some("account_inactive"),
        Some((_, true)) => Some("grant_target_is_ops"),
        _ if role.is_none_or(|(status, _)| status != "ACTIVE") => Some("role_not_active"),
        _ => None,
    })
}

/// Makes the moved grant under its chooser's rights.
pub async fn make(
    tx: Tx<'_, '_>,
    org: OrgId,
    m: &Move,
    note: &str,
    when: When,
) -> AccessResult<Outcome> {
    let (Some(to), Some(by)) = (m.to, m.chooser) else {
        return Err(AccessError::internal("a move without its place or chooser"));
    };
    let row = store::grant_row(tx, org, m.grant, false)
        .await?
        .ok_or_else(|| AccessError::not_found("grant_not_found", "no such grant"))?;
    let actor = Chooser::load(tx, org, by).await?.actor;
    let made = match remake(tx, &actor, &row, to, m.new_grant, when, m.activates_at).await {
        Ok(Some(made)) => made,
        Ok(None) => return Ok(Outcome::Moved(None)),
        Err(refusal) if refusal.is_refusal() => return Ok(Outcome::NotMoved(refusal.code)),
        Err(error) => return Err(error),
    };
    let new = made
        .write
        .as_ref()
        .ok_or_else(|| AccessError::internal("grant without its row"))?;
    let setup = phase_for_write(tx, org).await? == TenantPhase::Setup;
    act_as(tx, by).await?;
    let grant = NewGrant {
        row: new,
        change_mode: if setup { "SETUP" } else { "OPERATING" },
        reason_code: "ACCESS_CLEANUP",
        reason_note: Some(note),
        granted_by: by,
    };
    store::insert_with_deadline(tx, org, &grant, made.activates_at).await?;
    Ok(Outcome::Moved(Some(new.id)))
}

/// Holds back every other closing in the company until this one is over, so that two of them
/// never count each other's managers as the ones who remain.
pub async fn one_at_a_time(tx: Tx<'_, '_>, org: OrgId) -> AccessResult<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('access.last_manager'), hashtext($1))")
        .bind(org.as_uuid().to_string())
        .execute(tx.as_mut())
        .await?;
    Ok(())
}

/// Whether closing `units` ends the last access that can manage access: after that nobody
/// could give anybody access again. A move never helps, for whoever makes it can manage access.
pub async fn last_manager(
    tx: Tx<'_, '_>,
    org: OrgId,
    units: &[Uuid],
    on: OffsetDateTime,
) -> AccessResult<bool> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(bool_and(closing), false) FROM (
           SELECT g.scope_kind = 'DEPARTMENT' AND g.org_unit_id = ANY($2) AS closing
             FROM access_grants g
             JOIN access_roles r ON r.org_id = g.org_id AND r.id = g.role_id AND r.status = 'ACTIVE'
             JOIN access_role_lines l ON l.org_id = r.org_id AND l.role_id = r.id AND l.version = r.version
              AND l.domain = 'access' AND 'edit' = ANY(l.levels)
             JOIN users u ON u.org_id = g.org_id AND u.id = g.account_id AND u.is_active
            WHERE g.org_id = $1 AND g.status = 'ACTIVE' AND g.valid_from <= $3
              AND (g.valid_to IS NULL OR g.valid_to > $3)
           UNION ALL
           SELECT false FROM users WHERE org_id = $1 AND is_tenant_ops AND is_active) managers",
    )
    .bind(org.as_uuid())
    .bind(units)
    .bind(on)
    .fetch_one(tx.as_mut())
    .await?)
}
