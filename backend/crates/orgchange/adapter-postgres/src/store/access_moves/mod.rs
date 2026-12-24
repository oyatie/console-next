// SPDX-License-Identifier: LicenseRef-Proprietary
//! What becomes of the access given on the departments a change closes. It is chosen with the
//! change and belongs to it: nothing happens to the access before the change applies.
use crate::*;
use console_orgchange_domain::AccessMoveState;
use console_platform_access::closing::{Chooser, Move, Seen};
use console_platform_access::{AccessError, Refusal};
use console_platform_authz::access::{NodeKind, NodeRef, dept_path};
use std::collections::BTreeSet;

mod choose;
mod inbox;
mod settle;
mod shown;
pub use inbox::{OpenAccessMoves, open_access_moves_in_tx};
pub(crate) use settle::{closing, settle};
pub use shown::access_move_facts_in_tx;
use shown::view;

/// The day the departments close and the moment this is asked.
type When = (Date, OffsetDateTime);

/// A stored choice, and what became of it.
struct Stored {
    chosen: Move,
    decided: bool,
    outcome: Option<String>,
    code: Option<String>,
}

/// A grant on a closing department.
struct GrantOn {
    grant: Uuid,
    account: Uuid,
    account_name: String,
    role_name: String,
    unit: Uuid,
    /// Its account and role are still in use, and it has not ended by itself.
    needed: bool,
    stored: Option<Stored>,
}

impl GrantOn {
    fn state(&self) -> AccessMoveState {
        let Some(stored) = &self.stored else {
            return AccessMoveState::Undecided;
        };
        match stored.outcome.as_deref() {
            Some("MOVED") => AccessMoveState::Moved,
            Some("NOT_MOVED") if self.needed => AccessMoveState::NotMoved,
            Some(_) => AccessMoveState::Ended,
            None if !stored.decided => AccessMoveState::Asked,
            None if stored.chosen.to.is_none() => AccessMoveState::Ends,
            None => AccessMoveState::Moves,
        }
    }
}

/// Whether `status` is one in which the departments of a change are closed already; `None`
/// when the change is over without closing them.
fn has_closed(status: OrgChangeStatus) -> Option<bool> {
    match status {
        OrgChangeStatus::Applied | OrgChangeStatus::Settling | OrgChangeStatus::Archived => {
            Some(true)
        }
        OrgChangeStatus::InApproval | OrgChangeStatus::Approved => Some(false),
        status => status.is_draft_editable().then_some(false),
    }
}

/// The grants on the departments `request` closes: the live ones until it applies, after
/// that the ones it settled.
async fn grants_on(
    tx: Tx<'_, '_>,
    org: OrgId,
    id: Uuid,
    request: &RequestRow,
    (closed, on): (bool, Date),
) -> Result<Vec<GrantOn>, PgOrgChangeError> {
    let units: Vec<Uuid> = dissolved(&request.proposal).into_iter().collect();
    if units.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(
        "WITH held AS (SELECT g.*, u.display_name, r.name_ko, \
            u.is_active AND NOT u.is_tenant_ops AND r.status = 'ACTIVE' \
              AND (g.valid_to IS NULL OR (g.valid_to AT TIME ZONE 'Asia/Seoul')::date > $4) AS needed \
           FROM access_grants g \
           JOIN access_roles r ON r.org_id = g.org_id AND r.id = g.role_id \
           JOIN person_accounts_current u ON u.org_id = g.org_id AND u.id = g.account_id \
          WHERE g.org_id = $1 AND g.scope_kind = 'DEPARTMENT' AND g.org_unit_id = ANY($3)) \
         SELECT h.id AS grant_id, h.account_id, h.display_name, h.name_ko, h.org_unit_id, h.needed, \
                m.request_id IS NOT NULL AS stored, m.to_kind, m.to_node_id, m.chosen_by, m.authorized, \
                m.seen_valid_to, m.seen_role_version, m.seen_path, m.new_grant_id, m.activates_at, \
                m.outcome, m.outcome_code \
           FROM held h LEFT JOIN org_change_access_moves m \
             ON m.org_id = h.org_id AND m.grant_id = h.id AND m.request_id = $2 \
          WHERE CASE WHEN $5 THEN m.outcome IS NOT NULL ELSE h.needed AND h.status <> 'REVOKED' END \
          ORDER BY h.display_name, h.name_ko, h.id",
    )
    .bind(org.as_uuid())
    .bind(id)
    .bind(units)
    .bind(on)
    .bind(closed)
    .fetch_all(tx.as_mut())
    .await?;
    rows.iter().map(grant_from_row).collect()
}

fn grant_from_row(row: &PgRow) -> Result<GrantOn, PgOrgChangeError> {
    let grant = row.try_get("grant_id")?;
    let stored = if row.try_get("stored")? {
        let decided: bool = row.try_get("authorized")?;
        let kind: Option<String> = row.try_get("to_kind")?;
        let to = kind
            .and_then(|kind| NodeKind::parse(&kind))
            .zip(row.try_get::<Option<Uuid>, _>("to_node_id")?)
            .map(|(kind, id)| NodeRef { kind, id });
        let seen = Seen {
            valid_to: row.try_get("seen_valid_to")?,
            role_version: row
                .try_get::<Option<i32>, _>("seen_role_version")?
                .unwrap_or_default(),
            path: row
                .try_get::<Option<Vec<Uuid>>, _>("seen_path")?
                .unwrap_or_default(),
        };
        let chooser: Option<Uuid> = row.try_get("chosen_by")?;
        let new_grant: Option<Uuid> = row.try_get("new_grant_id")?;
        Some(Stored {
            chosen: Move {
                grant,
                to,
                chooser: chooser.filter(|_| decided),
                seen,
                new_grant: new_grant.unwrap_or_else(Uuid::new_v4),
                activates_at: row.try_get("activates_at")?,
            },
            decided,
            outcome: row.try_get("outcome")?,
            code: row.try_get("outcome_code")?,
        })
    } else {
        None
    };
    Ok(GrantOn {
        grant,
        account: row.try_get("account_id")?,
        account_name: row.try_get("display_name")?,
        role_name: row.try_get("name_ko")?,
        unit: row.try_get("org_unit_id")?,
        needed: row.try_get("needed")?,
        stored,
    })
}

/// Where the people of `unit` go when that is one place, else the nearest place above it that
/// stays; `None` right under the company.
async fn suggested(
    tx: Tx<'_, '_>,
    org: OrgId,
    proposal: &[OrgProposalOp],
    unit: Uuid,
) -> Result<Option<NodeRef>, PgOrgChangeError> {
    let closing = dissolved(proposal);
    let mut next = successor(proposal, unit);
    if next.is_none() {
        next = load_unit_head(tx, unit).await?.and_then(|h| h.parent_id);
    }
    let mut seen = BTreeSet::new();
    while let Some(at) = next.filter(|at| seen.insert(*at)) {
        if !closing.contains(&at)
            && let Some(node) = dept_path(tx, org, at).await?.0.into_iter().next()
        {
            return Ok(Some(node).filter(|n| n.kind != NodeKind::Tenant));
        }
        next = load_unit_head(tx, at).await?.and_then(|h| h.parent_id);
    }
    Ok(None)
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

/// Whether `chooser` may decide what becomes of `grant`, judged by the suggested place.
async fn entitled(
    tx: Tx<'_, '_>,
    chooser: &Chooser,
    grant: Uuid,
    to: Option<NodeRef>,
    (closed, when): (bool, When),
) -> Result<bool, PgOrgChangeError> {
    let Some(to) = to else {
        return Ok(chooser.manages_company());
    };
    let judged = chooser.judge(tx, grant, Some(to), closed, when).await;
    let judged = judged.map_err(access_error)?;
    Ok(judged
        .refusal
        .is_none_or(|refusal| refusal.kind != Refusal::Forbidden))
}

/// An access refusal under the kinds and codes a change's commands answer with.
pub(crate) fn access_error(error: AccessError) -> PgOrgChangeError {
    let AccessError {
        kind,
        code,
        message,
        ..
    } = error;
    match kind {
        Refusal::StepUpRequired => KernelError::forbidden(message).with_code(code),
        Refusal::StepUpFailed => KernelError::forbidden(message).with_code("step_up_failed"),
        Refusal::Forbidden => KernelError::forbidden(message).with_code(code),
        Refusal::Conflict => KernelError::conflict(message).with_code(code),
        Refusal::NotFound => KernelError::not_found(message).with_code(code),
        Refusal::BadRequest | Refusal::Invalid => KernelError::validation(message).with_code(code),
        Refusal::Unavailable => KernelError::unavailable(message),
        Refusal::Internal => KernelError::internal(message),
    }
    .into()
}
