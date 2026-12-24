// SPDX-License-Identifier: LicenseRef-Proprietary
//! The changes that wait for somebody who manages access.
use super::{Asked, Standing, access_error, grants_of_all, has_closed};
use crate::*;
use console_platform_access::closing::Chooser;

/// A change with access the caller may decide on.
#[derive(Debug, Clone)]
pub struct OpenAccessMoves {
    pub id: Uuid,
    pub code: String,
    pub label: String,
    pub effective_date: Date,
    pub created_at: OffsetDateTime,
    /// The department closed already, so the access is gone until this is decided.
    pub closed: bool,
    pub count: usize,
}

/// Every submitted change whose closing leaves access open that `actor` may decide on.
///
/// # Errors
/// A database failure, or an access rule that cannot be evaluated.
pub async fn open_access_moves_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    now: OffsetDateTime,
) -> Result<Vec<OpenAccessMoves>, PgOrgChangeError> {
    let chooser = Chooser::load(tx, org, *actor.as_uuid()).await;
    let chooser = chooser.map_err(access_error)?;
    if !chooser.manages_some() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(
        "SELECT r.* FROM org_change_requests r WHERE r.org_id = $1 AND ( \
           (r.status IN ('IN_APPROVAL', 'APPROVED') AND r.proposal @> '[{\"op\": \"DISSOLVE_ORG_UNIT\"}]') \
           OR EXISTS (SELECT 1 FROM org_change_access_moves m WHERE m.org_id = r.org_id \
                      AND m.request_id = r.id AND m.outcome = 'NOT_MOVED')) \
         ORDER BY r.effective_date, r.created_at, r.id",
    )
    .bind(org.as_uuid())
    .fetch_all(tx.as_mut())
    .await?;
    let today = now.to_offset(offset!(+9)).date();
    let mut changes = Vec::new();
    for row in &rows {
        let id: Uuid = row.try_get("id")?;
        let Ok(request) = request_row(row) else {
            tracing::warn!(request = %id, "org-change request skipped: its stored form does not parse");
            continue;
        };
        let Some(closed) = has_closed(request.status) else {
            continue;
        };
        changes.push((id, request, closed, row.try_get("created_at")?));
    }
    let asked: Vec<Asked<'_>> = changes
        .iter()
        .map(|(id, request, closed, _)| Asked {
            id: *id,
            request,
            closed: *closed,
            on: if *closed {
                today
            } else {
                request.effective_date.max(today)
            },
        })
        .collect();
    let mut grants = grants_of_all(tx, org, &asked).await?;
    for of in grants.values_mut() {
        of.retain(|g| g.state().is_open());
    }
    let open: Vec<_> = changes
        .iter()
        .filter_map(|(id, request, ..)| {
            let grants = grants.get(id)?;
            Some((request.proposal.as_slice(), grants.as_slice()))
        })
        .collect();
    let standing = Standing::load(tx, org, &open).await?;
    let mut out = Vec::new();
    for (id, request, closed, created_at) in &changes {
        // What one person may decide on a role in a department holds for everybody else's too.
        let mut may = BTreeMap::new();
        let count = grants.get(id).into_iter().flatten().filter(|g| {
            *may.entry((g.unit, g.role, g.account == *actor.as_uuid()))
                .or_insert_with(|| standing.entitled(&chooser, &request.proposal, g, *closed))
        });
        let count = count.count();
        if count > 0 {
            out.push(OpenAccessMoves {
                id: *id,
                code: request.code.clone(),
                label: request.target.label.clone(),
                effective_date: request.effective_date,
                created_at: *created_at,
                closed: *closed,
                count,
            });
        }
    }
    Ok(out)
}
