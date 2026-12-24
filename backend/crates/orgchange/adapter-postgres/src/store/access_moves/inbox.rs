// SPDX-License-Identifier: LicenseRef-Proprietary
//! The changes that wait for somebody who manages access.
use super::{When, access_error, entitled, grants_on, has_closed, suggested};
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
    let mut out = Vec::new();
    for row in &rows {
        let id: Uuid = row.try_get("id")?;
        let Ok(request) = request_row(row) else {
            tracing::warn!(request = %id, "org-change request skipped: its stored form does not parse");
            continue;
        };
        let Some(closed) = has_closed(request.status) else {
            continue;
        };
        let when: When = (request.effective_date.max(today), now);
        let on = if closed { today } else { when.0 };
        let mut count = 0;
        for grant in grants_on(tx, org, id, &request, (closed, on)).await? {
            if grant.state().is_open() {
                let to = suggested(tx, org, &request.proposal, grant.unit).await?;
                let may = entitled(tx, &chooser, grant.grant, to, (closed, when)).await?;
                count += usize::from(may);
            }
        }
        if count > 0 {
            out.push(OpenAccessMoves {
                id,
                code: request.code,
                label: request.target.label,
                effective_date: request.effective_date,
                created_at: row.try_get("created_at")?,
                closed,
                count,
            });
        }
    }
    Ok(out)
}
