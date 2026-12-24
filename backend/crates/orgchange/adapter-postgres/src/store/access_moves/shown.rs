// SPDX-License-Identifier: LicenseRef-Proprietary
//! The access on closing departments as it is shown: to whoever chooses, and to the approver.
use super::{GrantOn, When, entitled, grants_on, has_closed, suggested};
use crate::*;
use console_orgchange_domain::{
    AccessMoveFact, AccessMoveView, AccessPlace, AccessPlaceKind, AccessPlaceView,
};
use console_platform_access::closing::Chooser;
use console_platform_authz::access::{NodeKind, NodeRef};

/// What happens to the access on the departments the change `id` closes, as it stands now.
///
/// # Errors
/// A database failure, or a stored change that does not parse.
pub async fn access_move_facts_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    id: Uuid,
) -> Result<Vec<AccessMoveFact>, PgOrgChangeError> {
    let row = sqlx::query(SELECT_REQUEST).bind(id);
    let Some(row) = row.fetch_optional(tx.as_mut()).await? else {
        return Ok(Vec::new());
    };
    let request = request_row(&row)?;
    let Some(closed) = has_closed(request.status) else {
        return Ok(Vec::new());
    };
    let on = if closed {
        today_kst()
    } else {
        request.effective_date.max(today_kst())
    };
    let mut facts = Vec::new();
    for grant in grants_on(tx, org, id, &request, (closed, on)).await? {
        let to = grant.stored.as_ref().and_then(|s| s.chosen.to);
        let to = match to {
            Some(to) => place_view(tx, org, to).await?,
            None => None,
        };
        let unit = load_unit_head(tx, grant.unit).await?;
        facts.push(AccessMoveFact {
            state: grant.state(),
            code: grant.stored.as_ref().and_then(|s| s.code.clone()),
            account_name: Some(grant.account_name),
            role_name: grant.role_name,
            unit_name: unit.map(|h| h.name).unwrap_or_default(),
            to_name: to.map(|to| to.name),
        });
    }
    Ok(facts)
}

async fn place_view(
    tx: Tx<'_, '_>,
    org: OrgId,
    node: NodeRef,
) -> Result<Option<AccessPlaceView>, PgOrgChangeError> {
    let (kind, name) = match node.kind {
        NodeKind::Tenant => return Ok(None),
        NodeKind::Department => {
            let head = load_unit_head(tx, node.id).await?;
            (AccessPlaceKind::Department, head.map(|h| h.name))
        }
        NodeKind::Workplace => {
            let name = sqlx::query_scalar(
                "SELECT name FROM workplace_revisions WHERE org_id = $1 AND workplace_id = $2 \
                 ORDER BY version DESC LIMIT 1",
            );
            let name = name.bind(org.as_uuid()).bind(node.id);
            let name: Option<String> = name.fetch_optional(tx.as_mut()).await?.flatten();
            (AccessPlaceKind::Workplace, name)
        }
        NodeKind::LegalEntity => {
            let name = sqlx::query_scalar(
                "SELECT name FROM legal_entity_revisions WHERE org_id = $1 AND legal_entity_id = $2 \
                 ORDER BY version DESC LIMIT 1",
            );
            let name = name.bind(org.as_uuid()).bind(node.id);
            let name: Option<String> = name.fetch_optional(tx.as_mut()).await?.flatten();
            (AccessPlaceKind::LegalEntity, name)
        }
    };
    let place = AccessPlace {
        kind,
        node_id: node.id,
    };
    Ok(Some(AccessPlaceView {
        place,
        name: name.unwrap_or_default(),
    }))
}

/// `grant` as `chooser` sees it. `drafts`: they may still change the draft it belongs to.
pub(super) async fn view(
    tx: Tx<'_, '_>,
    org: OrgId,
    proposal: &[OrgProposalOp],
    grant: &GrantOn,
    (chooser, drafts): (&Chooser, Option<bool>),
    at: (bool, When),
) -> Result<AccessMoveView, PgOrgChangeError> {
    let state = grant.state();
    let suggested = suggested(tx, org, proposal, grant.unit).await?;
    let may_choose = match drafts {
        Some(drafts) => drafts,
        None => state.is_open() && entitled(tx, chooser, grant.grant, suggested, at).await?,
    };
    let to = grant.stored.as_ref().and_then(|s| s.chosen.to);
    let unit = load_unit_head(tx, grant.unit).await?;
    Ok(AccessMoveView {
        grant_id: grant.grant,
        state,
        code: grant.stored.as_ref().and_then(|s| s.code.clone()),
        account_id: grant.account,
        account_name: Some(grant.account_name.clone()),
        role_name: grant.role_name.clone(),
        unit_id: grant.unit,
        unit_name: unit.map(|h| h.name).unwrap_or_default(),
        to: match to {
            Some(to) => place_view(tx, org, to).await?,
            None => None,
        },
        suggested: match suggested {
            Some(to) => place_view(tx, org, to).await?,
            None => None,
        },
        may_choose,
    })
}
