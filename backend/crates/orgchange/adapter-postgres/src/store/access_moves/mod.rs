// SPDX-License-Identifier: LicenseRef-Proprietary
//! What becomes of the access given on the departments a change closes. It is chosen with the
//! change and belongs to it: nothing happens to the access before the change applies.
use crate::*;
use console_orgchange_domain::AccessMoveState;
use console_platform_access::closing::{Move, Seen};
use console_platform_access::{AccessError, Refusal};
use console_platform_authz::access::{NodeKind, NodeRef};

mod choose;
mod inbox;
mod settle;
mod shown;
mod standing;
pub use inbox::{OpenAccessMoves, open_access_moves_in_tx};
pub(crate) use settle::{closing, settle};
pub use shown::access_move_facts_in_tx;
use shown::view;
use standing::Standing;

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
    role: Uuid,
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

/// A change and the day its access is judged by; `closed` once its departments are.
struct Asked<'a> {
    id: Uuid,
    proposal: &'a [OrgProposalOp],
    closed: bool,
    on: Date,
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
    let asked = Asked {
        id,
        proposal: &request.proposal,
        closed,
        on,
    };
    let mut grants = grants_of_all(tx, org, &[asked]).await?;
    Ok(grants.remove(&id).unwrap_or_default())
}

/// [`grants_on`] of each change, in one read.
async fn grants_of_all(
    tx: Tx<'_, '_>,
    org: OrgId,
    asked: &[Asked<'_>],
) -> Result<BTreeMap<Uuid, Vec<GrantOn>>, PgOrgChangeError> {
    let (mut requests, mut units, mut closed, mut days) = (vec![], vec![], vec![], vec![]);
    for a in asked {
        for unit in dissolved(a.proposal) {
            requests.push(a.id);
            units.push(unit);
            closed.push(a.closed);
            days.push(a.on);
        }
    }
    let mut out: BTreeMap<Uuid, Vec<GrantOn>> = BTreeMap::new();
    if units.is_empty() {
        return Ok(out);
    }
    let rows = sqlx::query(
        "WITH held AS (SELECT g.*, a.request_id, a.closed, u.display_name, r.name_ko, \
            u.is_active AND NOT u.is_tenant_ops AND r.status = 'ACTIVE' \
              AND (g.valid_to IS NULL OR (g.valid_to AT TIME ZONE 'Asia/Seoul')::date > a.on_day) AS needed \
           FROM unnest($2::uuid[], $3::uuid[], $4::bool[], $5::date[]) a(request_id, unit_id, closed, on_day) \
           JOIN access_grants g ON g.org_unit_id = a.unit_id AND g.scope_kind = 'DEPARTMENT' \
           JOIN access_roles r ON r.org_id = g.org_id AND r.id = g.role_id \
           JOIN person_accounts_current u ON u.org_id = g.org_id AND u.id = g.account_id \
          WHERE g.org_id = $1) \
         SELECT h.request_id, h.id AS grant_id, h.account_id, h.display_name, h.role_id, h.name_ko, h.org_unit_id, h.needed, \
                m.request_id IS NOT NULL AS stored, m.to_kind, m.to_node_id, m.chosen_by, m.authorized, \
                m.seen_valid_to, m.seen_role_version, m.seen_path, m.new_grant_id, m.activates_at, \
                m.outcome, m.outcome_code \
           FROM held h LEFT JOIN org_change_access_moves m \
             ON m.org_id = h.org_id AND m.grant_id = h.id AND m.request_id = h.request_id \
          WHERE CASE WHEN h.closed THEN m.outcome IS NOT NULL ELSE h.needed AND h.status <> 'REVOKED' END \
          ORDER BY h.display_name, h.name_ko, h.id",
    )
    .bind(org.as_uuid())
    .bind(requests)
    .bind(units)
    .bind(closed)
    .bind(days)
    .fetch_all(tx.as_mut())
    .await?;
    for row in &rows {
        let grants = out.entry(row.try_get("request_id")?).or_default();
        grants.push(grant_from_row(row)?);
    }
    Ok(out)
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
        role: row.try_get("role_id")?,
        role_name: row.try_get("name_ko")?,
        unit: row.try_get("org_unit_id")?,
        needed: row.try_get("needed")?,
        stored,
    })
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
