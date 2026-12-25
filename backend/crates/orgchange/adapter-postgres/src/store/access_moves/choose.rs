// SPDX-License-Identifier: LicenseRef-Proprietary
//! Reading and choosing what becomes of the access on closing departments.
use super::settle::record;
use super::{GrantOn, Standing, When, access_error, grants_on, has_closed, view};
use crate::*;
use console_orgchange_domain::{AccessMoveChoice, AccessMoves, AccessPlace, AccessPlaceKind};
use console_platform_access::closing::{self as access, Chooser, Judged, Move, Outcome};
use console_platform_access::{AccessService, Refusal, StepUp};
use console_platform_authz::Principal;
use console_platform_authz::access::{NodeKind, NodeRef};
use console_platform_authz::cedar_pbac::visible::{DecisionFacts, load_facts};
use serde_json::json;

fn node(place: AccessPlace) -> NodeRef {
    NodeRef {
        kind: match place.kind {
            AccessPlaceKind::LegalEntity => NodeKind::LegalEntity,
            AccessPlaceKind::Workplace => NodeKind::Workplace,
            AccessPlaceKind::Department => NodeKind::Department,
        },
        id: place.node_id,
    }
}

fn may_draft(
    facts: &DecisionFacts,
    org: OrgId,
    actor: UserId,
    request: &RequestRow,
) -> Result<(), PgOrgChangeError> {
    use crate::store::draft_admission as draft;
    draft::require(facts, org, actor, &request.target)?;
    draft::require_proposal(facts, org, actor, &request.proposal)?;
    draft::require_drafter_of_returned(request, actor)
}

fn stale_choice() -> PgOrgChangeError {
    KernelError::conflict("what becomes of this access is settled or no longer open")
        .with_code("lifecycle.refuse.stale_version")
        .into()
}

/// The change as `actor` meets it here: who chooses, what is open, and at which moment.
struct Open {
    request: RequestRow,
    version: String,
    chooser: Chooser,
    closed: bool,
    /// Whether the viewer may still change the draft; `None` once it is submitted.
    drafts: Option<bool>,
    grants: Vec<GrantOn>,
    standing: Standing,
    when: When,
    concealed: bool,
}

async fn open(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    id: Uuid,
    lock: bool,
) -> Result<Open, PgOrgChangeError> {
    let (request, facts) = if lock {
        crate::store::draft_admission::lock(tx, org, actor, id).await?
    } else {
        let facts = load_facts(tx, org, *actor.as_uuid()).await?;
        let row = sqlx::query(SELECT_REQUEST).bind(id);
        let row = row.fetch_optional(tx.as_mut()).await?;
        let row = row.ok_or_else(crate::store::draft_admission::concealed)?;
        (request_row(&row)?, facts)
    };
    // Read before the choices: they are never older than the version they go by.
    let version = crate::store::decision_admission::version_in_tx(tx, id).await?;
    let now = OffsetDateTime::now_utc();
    let when = (request.effective_date.max(today_kst()), now);
    let closed = has_closed(request.status);
    let grants = match closed {
        Some(closed) => {
            // A grant settled already is judged by today, one that will be by its day.
            let on = if closed { today_kst() } else { when.0 };
            grants_on(tx, org, id, &request, (closed, on)).await?
        }
        None => Vec::new(),
    };
    let standing = Standing::load(tx, org, &[(&request.proposal, &grants)]).await?;
    let chooser = Chooser::load(tx, org, *actor.as_uuid()).await;
    let editable = request.status.is_draft_editable();
    Ok(Open {
        version,
        chooser: chooser.map_err(access_error)?,
        closed: closed.unwrap_or_default(),
        drafts: editable.then(|| may_draft(&facts, org, actor, &request).is_ok()),
        grants,
        standing,
        when,
        concealed: confined_people(&facts)?.is_some(),
        request,
    })
}

async fn views(
    tx: Tx<'_, '_>,
    org: OrgId,
    reads: bool,
    open: &Open,
) -> Result<AccessMoves, PgOrgChangeError> {
    let mut moves = Vec::with_capacity(open.grants.len());
    for grant in &open.grants {
        let viewer = (&open.chooser, open.drafts);
        let of = (open.request.proposal.as_slice(), open.closed);
        let mut row = view(tx, org, of, grant, &open.standing, viewer).await?;
        if !row.may_choose {
            if !reads {
                continue;
            }
            if open.concealed {
                row.account_id = Uuid::nil();
                row.account_name = None;
            }
        }
        moves.push(row);
    }
    Ok(AccessMoves {
        version: open.version.clone(),
        moves,
    })
}

/// What the caller meets; a change they may not read and decide nothing on is absent.
async fn shown(
    tx: Tx<'_, '_>,
    org: OrgId,
    reads: bool,
    open: &Open,
) -> Result<AccessMoves, PgOrgChangeError> {
    let out = views(tx, org, reads, open).await?;
    if !reads && out.moves.is_empty() {
        return Err(crate::store::draft_admission::concealed().into());
    }
    Ok(out)
}

impl PgOrgChangeStore {
    /// What becomes of the access on the departments the change closes. `reads`: the caller
    /// may read the change; anybody else meets only what they may decide.
    pub async fn access_moves(
        &self,
        actor: UserId,
        id: Uuid,
        reads: bool,
    ) -> Result<AccessMoves, PgOrgChangeError> {
        let org = current_org().map_err(KernelError::from)?;
        with_org_conn(&self.pool, org, |tx| {
            Box::pin(async move {
                let open = open(tx, org, actor, id, false).await?;
                shown(tx, org, reads, &open).await
            })
        })
        .await
    }

    /// Stores what becomes of the access: with a draft whatever its drafter asks for, decided
    /// only where they may manage it; later only by whoever manages access, and only what is
    /// still open. On departments that closed already the move is made at once.
    pub async fn choose_access_moves(
        &self,
        principal: &Principal,
        id: Uuid,
        reads: bool,
        choices: Vec<AccessMoveChoice>,
        step_up: Option<StepUp>,
    ) -> Result<AccessMoves, PgOrgChangeError> {
        let org = current_org().map_err(KernelError::from)?;
        let service = self.access.clone();
        let service: AccessService = service
            .ok_or_else(|| KernelError::unavailable("access management is not configured"))?;
        let proved = service.require_step_up(principal, step_up).await;
        proved.map_err(access_error)?;
        let actor = principal.user_id;
        with_audits(&self.pool, org, move |tx| {
            Box::pin(async move {
                let at = open(tx, org, actor, id, true).await?;
                shown(tx, org, reads, &at).await?;
                if at.drafts == Some(false) {
                    return Err(crate::store::draft_admission::concealed().into());
                }
                let mut told = Vec::with_capacity(choices.len());
                let mut stored = false;
                for choice in &choices {
                    let (decided, new) =
                        keep(tx, (org, *actor.as_uuid()), id, &at, *choice).await?;
                    stored |= new;
                    told.push(
                        json!({"grant": choice.grant_id, "to": choice.to, "decided": decided}),
                    );
                }
                if stored && at.request.status == OrgChangeStatus::InApproval {
                    changed_under_approval(tx, (org, actor), id, at.when.1).await?;
                }
                let done = audit(
                    org,
                    actor,
                    "org_change.access_moves.choose",
                    "org_change_request",
                    id.to_string(),
                    at.when.1,
                )?;
                let after = open(tx, org, actor, id, false).await?;
                let out = views(tx, org, reads, &after).await?;
                Ok((out, vec![done.with_snapshots(None, Some(json!(told)))]))
            })
        })
        .await
    }
}

/// Whoever read the change before the choice may not decide on it as it is now.
async fn changed_under_approval(
    tx: Tx<'_, '_>,
    (org, actor): (OrgId, UserId),
    id: Uuid,
    now: OffsetDateTime,
) -> Result<(), PgOrgChangeError> {
    sqlx::query("UPDATE org_change_requests SET updated_at = $2 WHERE id = $1")
        .bind(id)
        .bind(now)
        .execute(tx.as_mut())
        .await?;
    insert_event(tx, org, id, actor, "access.choose", None, None, None, now).await
}

/// Keeps one choice; answers whether it is decided or only asked for, and whether it is new.
async fn keep(
    tx: Tx<'_, '_>,
    (org, by): (OrgId, Uuid),
    id: Uuid,
    open: &Open,
    choice: AccessMoveChoice,
) -> Result<(bool, bool), PgOrgChangeError> {
    let grant = open.grants.iter().find(|g| g.grant == choice.grant_id);
    let grant = grant.ok_or_else(stale_choice)?;
    if open.drafts.is_none() {
        if !grant.state().is_open() {
            return Err(stale_choice());
        }
        let (proposal, by) = (&open.request.proposal, &open.chooser);
        if !open.standing.entitled(by, proposal, grant, open.closed) {
            return Err(
                KernelError::forbidden("access management is not granted here")
                    .with_code("access_denied")
                    .into(),
            );
        }
    }
    let to = choice.to.map(node);
    if to.is_some_and(|to| dissolved(&open.request.proposal).contains(&to.id)) {
        return Err(KernelError::conflict("the chosen place closes too")
            .with_code("scope_node_closed")
            .into());
    }
    let judged = open
        .chooser
        .judge(tx, grant.grant, to, open.closed, open.when);
    let judged = judged.await.map_err(access_error)?;
    let decided = match &judged.refusal {
        None => true,
        Some(refusal) if refusal.kind == Refusal::Forbidden && open.drafts.is_some() => false,
        Some(refusal) => return Err(access_error(refusal.clone())),
    };
    let same = grant
        .stored
        .as_ref()
        .is_some_and(|s| s.decided == decided && s.chosen.to == to && s.chosen.seen == judged.seen);
    if same && !open.closed {
        return Ok((decided, false));
    }
    let chosen = store_choice(tx, (org, by), (id, grant.grant), to, (&judged, decided)).await?;
    if open.closed {
        let outcome = if to.is_none() {
            Outcome::Ended(None)
        } else {
            let made = access::make(tx, org, &chosen, &open.request.code, open.when).await;
            made.map_err(access_error)?
        };
        if let Outcome::NotMoved(code) = outcome {
            return Err(KernelError::conflict("the access cannot be given there")
                .with_code(code)
                .into());
        }
        record(tx, (org, id, grant.grant), outcome, open.when.1).await?;
    } else if let Some(waits) = judged.activates_at {
        let told = access::announce(tx, org, (chosen.new_grant, by), waits).await;
        told.map_err(access_error)?;
    }
    Ok((decided, true))
}

async fn store_choice(
    tx: Tx<'_, '_>,
    (org, by): (OrgId, Uuid),
    (request, grant): (Uuid, Uuid),
    to: Option<NodeRef>,
    (judged, decided): (&Judged, bool),
) -> Result<Move, PgOrgChangeError> {
    let chosen = Move {
        grant,
        to,
        chooser: decided.then_some(by),
        seen: judged.seen.clone(),
        new_grant: Uuid::new_v4(),
        activates_at: judged.activates_at,
    };
    sqlx::query(
        "INSERT INTO org_change_access_moves (org_id, request_id, grant_id, to_kind, to_node_id, chosen_by, \
           chosen_at, authorized, seen_valid_to, seen_role_version, seen_path, new_grant_id, activates_at) \
         VALUES ($1, $2, $3, $4, $5, $6, now(), $7, $8, $9, $10, $11, $12) \
         ON CONFLICT (org_id, request_id, grant_id) DO UPDATE SET to_kind = EXCLUDED.to_kind, \
           to_node_id = EXCLUDED.to_node_id, chosen_by = EXCLUDED.chosen_by, chosen_at = EXCLUDED.chosen_at, \
           authorized = EXCLUDED.authorized, seen_valid_to = EXCLUDED.seen_valid_to, \
           seen_role_version = EXCLUDED.seen_role_version, seen_path = EXCLUDED.seen_path, \
           new_grant_id = EXCLUDED.new_grant_id, activates_at = EXCLUDED.activates_at",
    )
    .bind(org.as_uuid())
    .bind(request)
    .bind(grant)
    .bind(to.map(|to| to.kind.as_str()))
    .bind(to.map(|to| to.id))
    .bind(by)
    .bind(decided)
    .bind(chosen.seen.valid_to)
    .bind(chosen.seen.role_version)
    .bind(&chosen.seen.path)
    .bind(chosen.new_grant)
    .bind(chosen.activates_at)
    .execute(tx.as_mut())
    .await?;
    Ok(chosen)
}
