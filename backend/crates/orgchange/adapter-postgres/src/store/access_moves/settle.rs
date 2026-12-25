// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the closing itself does with the access: asked before the departments close, done after.
use super::{AccessMoveState, access_error, grants_on};
use crate::*;
use console_platform_access::closing::{self as access, Move, Outcome, Stale};
use serde_json::json;

/// The choices of a change about to close departments, and which of them no longer hold.
pub(crate) struct Closing {
    units: Vec<Uuid>,
    moves: Vec<Move>,
    stale: Stale,
}

/// Reads the choices while the departments still stand; `None` when `request` closes none.
pub(crate) async fn closing(
    tx: Tx<'_, '_>,
    org: OrgId,
    id: Uuid,
    request: &RequestRow,
    when: (Date, OffsetDateTime),
) -> Result<Option<Closing>, PgOrgChangeError> {
    let units: Vec<Uuid> = dissolved(&request.proposal).into_iter().collect();
    if units.is_empty() {
        return Ok(None);
    }
    let alone = access::one_at_a_time(tx, org).await;
    alone.map_err(access_error)?;
    let last = access::last_manager(tx, org, &units, when.1).await;
    if last.map_err(access_error)? {
        return Err(last_manager_refusal().into());
    }
    let mut moves = Vec::new();
    for grant in grants_on(tx, org, id, request, (false, when.0)).await? {
        // Asked for and never decided is as open as never chosen.
        if grant.state() != AccessMoveState::Asked {
            moves.extend(grant.stored.map(|s| s.chosen));
        }
    }
    let stale = access::stale(tx, org, &moves, when).await;
    Ok(Some(Closing {
        units,
        moves,
        stale: stale.map_err(access_error)?,
    }))
}

fn last_manager_refusal() -> KernelError {
    KernelError::conflict("closing the department would leave nobody who can manage access")
        .with_code(console_orgchange_domain::LAST_ACCESS_MANAGER)
}

/// Ends the access on the departments just closed, makes the moves that hold and records what
/// became of each.
pub(crate) async fn settle(
    tx: Tx<'_, '_>,
    (org, actor, now, today): (OrgId, UserId, OffsetDateTime, Date),
    id: Uuid,
    code: &str,
    closing: Option<Closing>,
) -> Result<Option<AuditEvent>, PgOrgChangeError> {
    let Some(Closing {
        units,
        moves,
        stale,
    }) = closing
    else {
        return Ok(None);
    };
    let by = *actor.as_uuid();
    let chosen = (moves.as_slice(), &stale);
    let settled = access::settle(tx, org, by, &units, chosen, code, (today, now)).await;
    let settled = settled.map_err(access_error)?;
    let mut told = Vec::with_capacity(settled.len());
    for (grant, outcome) in settled {
        record(tx, (org, id, grant), outcome, now).await?;
        let (outcome, code, new) = parts(outcome);
        told.push(json!({"grant": grant, "outcome": outcome, "code": code, "new_grant": new}));
    }
    if told.is_empty() {
        return Ok(None);
    }
    let done = audit(
        org,
        actor,
        "org_change.access_moves.settle",
        "org_change_request",
        id.to_string(),
        now,
    )?;
    Ok(Some(done.with_snapshots(None, Some(json!(told)))))
}

pub(super) fn parts(outcome: Outcome) -> (&'static str, Option<&'static str>, Option<Uuid>) {
    match outcome {
        Outcome::Ended(code) => ("ENDED", code, None),
        Outcome::Moved(new) => ("MOVED", None, new),
        Outcome::NotMoved(code) => ("NOT_MOVED", Some(code), None),
    }
}

pub(super) async fn record(
    tx: Tx<'_, '_>,
    (org, request, grant): (OrgId, Uuid, Uuid),
    outcome: Outcome,
    now: OffsetDateTime,
) -> Result<(), PgOrgChangeError> {
    let (outcome, code, new) = parts(outcome);
    sqlx::query(
        "INSERT INTO org_change_access_moves (org_id, request_id, grant_id, outcome, outcome_code, settled_at) \
         VALUES ($1, $2, $3, $4, $5, $7) \
         ON CONFLICT (org_id, request_id, grant_id) DO UPDATE SET outcome = EXCLUDED.outcome, \
           outcome_code = EXCLUDED.outcome_code, settled_at = EXCLUDED.settled_at, new_grant_id = $6",
    )
    .bind(org.as_uuid())
    .bind(request)
    .bind(grant)
    .bind(outcome)
    .bind(code)
    .bind(new)
    .bind(now)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
