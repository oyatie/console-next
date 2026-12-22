// SPDX-License-Identifier: LicenseRef-Proprietary
//! The few columns the scope rules judge a request by, read without its summary.
use crate::*;
use console_platform_authz::cedar_pbac::visible::DecisionFacts;

/// The columns [`ScopeRow::parse`] reads, in its order, for `concat!` into static SQL.
macro_rules! scope_columns {
    () => {
        "r.id, r.status, r.target_kind, r.target_ref, r.target_label, r.proposal"
    };
}
pub(super) use scope_columns;

pub(super) type RawScopeRow = (Uuid, String, String, String, String, Value);

/// A request's target and proposal, the nodes every scope rule judges.
pub(super) struct ScopeRow {
    pub(super) id: Uuid,
    pub(super) status: String,
    pub(super) target: OrgChangeTarget,
    pub(super) proposal: Vec<OrgProposalOp>,
}

impl ScopeRow {
    /// `None` for a stored request this release cannot read; it is logged and judged
    /// unreadable, so one bad row does not fail a whole list.
    pub(super) fn parse(
        (id, status, kind, target_ref, label, proposal): RawScopeRow,
    ) -> Option<Self> {
        let parsed = TargetKind::from_db(&kind)
            .map_err(PgOrgChangeError::from)
            .and_then(|kind| Ok((kind, parse_proposal(&proposal)?)));
        match parsed {
            Ok((kind, proposal)) => Some(Self {
                id,
                status,
                target: OrgChangeTarget {
                    kind,
                    target_ref,
                    label,
                },
                proposal,
            }),
            Err(error) => {
                tracing::warn!(request = %id, error = %error, "org-change request skipped: its stored form does not parse");
                None
            }
        }
    }

    /// Whether a confined reader's `org_change_read` grants reach every node.
    pub(super) fn readable(
        &self,
        access: &DecisionFacts,
        org: OrgId,
    ) -> Result<bool, PgOrgChangeError> {
        super::draft_admission::reads_request(access, org, &self.target, &self.proposal)
    }
}

/// One request's scope columns, or `None` when it does not exist or does not parse.
pub(super) async fn load(tx: Tx<'_, '_>, id: Uuid) -> Result<Option<ScopeRow>, PgOrgChangeError> {
    let row: Option<RawScopeRow> = sqlx::query_as(concat!(
        "SELECT ",
        scope_columns!(),
        " FROM org_change_requests r WHERE r.id = $1"
    ))
    .bind(id)
    .fetch_optional(tx.as_mut())
    .await?;
    Ok(row.and_then(ScopeRow::parse))
}
