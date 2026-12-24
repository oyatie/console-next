// SPDX-License-Identifier: LicenseRef-Proprietary
//! Other open changes to the departments a draft changes, which its drafter may not know of.
use super::scope_row::ScopeRow;
use crate::*;
use console_orgchange_domain::PreflightOtherChange;
use console_platform_authz::cedar_pbac::visible::DecisionFacts;

const OTHER_OPEN_CHANGE: &str = "OTHER_OPEN_CHANGE";

/// How a proposal touches a department.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Touch {
    /// People or departments go under it.
    Uses,
    Renames,
    /// It moves, closes, or its people leave.
    Changes,
}

/// shortcut: departments below or above the ones a change names are not compared, so a move of a
/// parent and a change of its child are each other's surprise; compare subtrees if that comes up.
fn touched(proposal: &[OrgProposalOp]) -> BTreeMap<Uuid, Touch> {
    let mut all = BTreeMap::new();
    let mut add = |id: Option<Uuid>, touch: Touch| {
        if let Some(id) = id {
            let most = all.entry(id).or_insert(touch);
            *most = touch.max(*most);
        }
    };
    let named = |id: &str| Uuid::parse_str(id.trim()).ok();
    for op in proposal {
        match op {
            OrgProposalOp::RenameOrgUnit { org_unit_id, .. } => {
                add(Some(*org_unit_id), Touch::Renames);
            }
            OrgProposalOp::MoveOrgUnit {
                org_unit_id,
                parent_id,
            } => {
                add(Some(*org_unit_id), Touch::Changes);
                add(Some(*parent_id), Touch::Uses);
            }
            OrgProposalOp::DissolveOrgUnit {
                org_unit_id,
                merged_into,
            } => {
                add(Some(*org_unit_id), Touch::Changes);
                add(*merged_into, Touch::Uses);
            }
            OrgProposalOp::ReassignOrgUnit {
                from_org_unit,
                to_org_unit,
                ..
            } => {
                add(named(from_org_unit), Touch::Changes);
                add(named(to_org_unit), Touch::Uses);
            }
            OrgProposalOp::CreateOrgUnit { parent_id, .. } => add(*parent_id, Touch::Uses),
            _ => {}
        }
    }
    all
}

/// Whether two changes meet on a department: both alter it, or one uses what the other changes.
fn meet(a: &BTreeMap<Uuid, Touch>, b: &BTreeMap<Uuid, Touch>) -> bool {
    a.iter().any(|(id, one)| {
        b.get(id).is_some_and(|other| {
            one.max(other) == &Touch::Changes || (one, other) == (&Touch::Renames, &Touch::Renames)
        })
    })
}

type OpenRow = (
    Uuid,
    String,
    String,
    String,
    String,
    Value,
    String,
    Date,
    Option<String>,
);

/// Warns of the changes in approval or scheduled that meet `request` on a department. `reader`:
/// who is told which ones, and whether without their writers; a submission keeps the count.
pub(super) async fn warn_of_open_changes(
    tx: Tx<'_, '_>,
    org: OrgId,
    id: Uuid,
    request: &RequestRow,
    reader: Option<(&DecisionFacts, bool)>,
    report: &mut PreflightReport,
) -> Result<(), PgOrgChangeError> {
    let mine = touched(&request.proposal);
    if mine.is_empty() {
        return Ok(());
    }
    let rows: Vec<OpenRow> = sqlx::query_as(concat!(
        "SELECT ",
        super::scope_row::scope_columns!(),
        ", r.code, r.effective_date, u.display_name FROM org_change_requests r \
         LEFT JOIN person_accounts_current u ON u.org_id = r.org_id AND u.id = r.drafted_by \
         WHERE r.org_id = $1 AND r.id <> $2 AND r.status IN ('IN_APPROVAL', 'APPROVED') \
         ORDER BY r.effective_date, r.created_at, r.id"
    ))
    .bind(org.as_uuid())
    .bind(id)
    .fetch_all(tx.as_mut())
    .await?;
    let (mut count, mut changes) = (0, Vec::new());
    for (id, status, kind, target, label, proposal, code, effective_date, name) in rows {
        let Some(row) = ScopeRow::parse((id, status, kind, target, label, proposal)) else {
            continue;
        };
        if !meet(&mine, &touched(&row.proposal)) {
            continue;
        }
        count += 1;
        let Some((access, confined)) = reader else {
            continue;
        };
        if !confined || row.readable(access, org)? {
            changes.push(PreflightOtherChange {
                id,
                code,
                drafted_by_name: name.filter(|_| !confined),
                effective_date,
            });
        }
    }
    if count == 0 {
        report.passed.push(OTHER_OPEN_CHANGE.to_owned());
        return Ok(());
    }
    report.warnings.push(PreflightWarning {
        code: OTHER_OPEN_CHANGE.to_owned(),
        label: "Other open changes to the same department".to_owned(),
        dependent_kind: Some("org_change".to_owned()),
        count: Some(count),
        acknowledge: false,
        changes,
    });
    Ok(())
}
