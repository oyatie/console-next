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
/// A database failure, a stored request that does not parse, or a read scope
/// the access engine cannot evaluate.
pub async fn inbox_scope_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    access: &DecisionFacts,
) -> Result<InboxScope, PgOrgChangeError> {
    let rows: Vec<(Uuid, String, String, String, String, Value)> = sqlx::query_as(
        "SELECT id, status, target_kind, target_ref, target_label, proposal \
         FROM org_change_requests WHERE org_id = $1 AND (status = 'APPROVED' OR (drafted_by = $2 \
           AND status IN ('DRAFT','PRECHECKED','RETURNED','REJECTED','SETTLING','IN_APPROVAL')))",
    )
    .bind(org.as_uuid())
    .bind(actor.as_uuid())
    .fetch_all(tx.as_mut())
    .await?;
    let mut scope = InboxScope {
        readable: confined_people(access)?.map(|_| Vec::new()),
        applicable: Vec::new(),
    };
    for (id, status, kind, target_ref, label, proposal) in rows {
        let target = OrgChangeTarget {
            kind: TargetKind::from_db(&kind)?,
            target_ref,
            label,
        };
        let proposal = parse_proposal(&proposal)?;
        if let Some(readable) = &mut scope.readable
            && super::draft_admission::reads_request(access, org, &target, &proposal)?
        {
            readable.push(id);
        }
        // A node the engine cannot place is one the caller cannot apply.
        let applies = |op: Result<bool, PgOrgChangeError>| op.unwrap_or(false);
        if status == "APPROVED"
            && applies(super::draft_admission::allows(
                access,
                org,
                actor,
                Feature::OrgChangeApply,
                &target,
            ))
            && applies(super::draft_admission::proposal_allows(
                access,
                org,
                actor,
                Feature::OrgChangeApply,
                &proposal,
            ))
        {
            scope.applicable.push(id);
        }
    }
    Ok(scope)
}
