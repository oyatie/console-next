// SPDX-License-Identifier: LicenseRef-Proprietary
//! The org changes Home may show a caller confined to its own grants.
use crate::*;
use console_platform_authz::{Feature, cedar_pbac::visible::DecisionFacts};

/// How far Home reaches for a caller confined to its own grants.
pub struct InboxScope {
    /// The requests the change list shows the caller, or `None` when its
    /// `org_change_read` grants reach the whole tenant.
    pub readable: Option<Vec<Uuid>>,
    /// The approved requests whose every node the caller may apply.
    pub applicable: Vec<Uuid>,
}

/// Judges the caller's own open requests and every approved one: beyond the
/// approval queue, which the step authority admits, these are all Home shows.
///
/// # Errors
/// A database failure or a read scope the access engine cannot evaluate. A stored
/// request that does not parse is skipped as unreadable.
pub async fn inbox_scope_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    access: &DecisionFacts,
) -> Result<InboxScope, PgOrgChangeError> {
    let rows: Vec<super::scope_row::RawScopeRow> = sqlx::query_as(concat!(
        "SELECT ",
        super::scope_row::scope_columns!(),
        " FROM org_change_requests r WHERE r.org_id = $1 AND (r.status = 'APPROVED' \
           OR (r.drafted_by = $2 \
             AND r.status IN ('DRAFT','PRECHECKED','RETURNED','REJECTED','SETTLING','IN_APPROVAL')))"
    ))
    .bind(org.as_uuid())
    .bind(actor.as_uuid())
    .fetch_all(tx.as_mut())
    .await?;
    let mut scope = InboxScope {
        readable: confined_people(access)?.map(|_| Vec::new()),
        applicable: Vec::new(),
    };
    for row in rows
        .into_iter()
        .filter_map(super::scope_row::ScopeRow::parse)
    {
        if let Some(readable) = &mut scope.readable
            && row.readable(access, org)?
        {
            readable.push(row.id);
        }
        if row.status == "APPROVED"
            && super::apply_reach::reaches(
                access,
                org,
                actor,
                Feature::OrgChangeApply,
                &row.target,
                &row.proposal,
            )
        {
            scope.applicable.push(row.id);
        }
    }
    Ok(scope)
}
