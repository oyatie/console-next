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

/// Who is told of the changes a check meets.
#[derive(Clone, Copy)]
pub(super) enum Told<'a> {
    /// A submission keeps how many there are.
    Count,
    /// Whoever reads every org change.
    Everything,
    /// Whose access covers part of the tenant: only those within it, and not who wrote them.
    Within(&'a DecisionFacts),
}

/// Brings what `detail`'s check says of other changes to now, for this reader; while it waits
/// for approval, also whether the day it would take effect on is closed.
pub(super) async fn as_of_now(
    tx: Tx<'_, '_>,
    org: OrgId,
    told: Told<'_>,
    detail: &mut OrgChangeDetail,
) -> Result<(), PgOrgChangeError> {
    let Some(report) = &mut detail.preflight else {
        return Ok(());
    };
    let decided = detail.summary.status == OrgChangeStatus::InApproval;
    let old = |code: &str| code == OTHER_OPEN_CHANGE || decided && code == FREEZE_WINDOW_REVIEW;
    report.warnings.retain(|w| !old(&w.code));
    report.passed.retain(|code| !old(code));
    if decided {
        let on = detail.summary.effective_date.max(today_kst());
        match freeze_review(tx, on).await? {
            Some(frozen) => report.warnings.push(frozen),
            None => report.passed.push(FREEZE_WINDOW_REVIEW.to_owned()),
        }
    }
    warn_of_open_changes(tx, org, detail.summary.id, &detail.proposal, told, report).await
}

/// Warns of the changes in approval or scheduled that meet `proposal` on a department.
pub(super) async fn warn_of_open_changes(
    tx: Tx<'_, '_>,
    org: OrgId,
    id: Uuid,
    proposal: &[OrgProposalOp],
    told: Told<'_>,
    report: &mut PreflightReport,
) -> Result<(), PgOrgChangeError> {
    let mine = touched(proposal);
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
        let drafted_by_name = match told {
            Told::Everything => name,
            Told::Within(access) if row.readable(access, org)? => None,
            Told::Count | Told::Within(_) => continue,
        };
        changes.push(PreflightOtherChange {
            id,
            code,
            drafted_by_name,
            effective_date,
        });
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
