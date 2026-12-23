// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a submission does, computed once for the check that shows it and the submission that
//! does it: whether it is routed, the approval line it creates, and the receipt that ties the
//! two together.
use super::approval_policy::PlannedStep;
use super::draft_admission::RequestNodes;
use crate::*;
use console_settings_adapter_postgres::approval_routes_for_read_in_tx;
use serde_json::json;

/// Setup routes only what applies now; one dated later keeps the route that holds from
/// go-live, so it never waits as approved to land unseen after go-live. `write` holds the
/// tenant's phase until the caller commits.
pub(super) async fn routed_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    effective_date: Date,
    write: bool,
) -> Result<bool, PgOrgChangeError> {
    let key = SettingKey::ApprovalPolicyOrgStructure;
    Ok(if today_kst() < effective_date {
        approval_route_configured_in_tx(tx.as_mut(), org, key).await?
    } else if write {
        approval_routes_in_tx(tx.as_mut(), org, key).await?
    } else {
        approval_routes_for_read_in_tx(tx.as_mut(), org, key).await?
    })
}

/// The approval line `request` gets when it is submitted now, refused where a step has no
/// head or nobody but the drafter can decide it.
pub(super) async fn line_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    request: &RequestRow,
    nodes: &RequestNodes,
    policies: bool,
) -> Result<Vec<PlannedStep>, PgOrgChangeError> {
    let steps =
        super::approval_policy::plan_steps_in_tx(tx, org, request, nodes, today_kst(), policies)
            .await?;
    super::step_authority::refuse_undecidable_in_tx(tx, org, request.drafted_by, nodes, &steps)
        .await?;
    Ok(steps)
}

/// The planned steps as the check answers them; `names` where the reader may know who decides.
pub(super) async fn planned_views(
    tx: Tx<'_, '_>,
    steps: &[PlannedStep],
    names: bool,
) -> Result<Vec<PlannedStepView>, PgOrgChangeError> {
    let ids: Vec<Uuid> = steps
        .iter()
        .filter_map(|step| step.assigned_user_id.filter(|_| names))
        .collect();
    let named: BTreeMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id, display_name FROM person_accounts_current WHERE id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(tx.as_mut())
    .await?
    .into_iter()
    .collect();
    Ok(steps
        .iter()
        .map(|step| PlannedStepView {
            step_order: step.step_order,
            role_key: step.role_key.clone(),
            assigned_user_name: step.assigned_user_id.and_then(|id| named.get(&id).cloned()),
            due_at: step.due_at.to_offset(time::UtcOffset::UTC),
        })
        .collect())
}

/// Everything the drafter decides on: what is submitted, what it warns of and alters, and who
/// decides it. Deadlines move with the day and are left out.
pub(super) fn receipt(
    request: &RequestRow,
    report: &PreflightReport,
    steps: Option<&[PlannedStep]>,
) -> String {
    let steps = steps.map(|steps| {
        steps
            .iter()
            .map(|step| {
                let mut eligible = step.eligible_user_ids.clone().unwrap_or_default();
                eligible.sort_unstable();
                json!([step.role_key, step.assigned_user_id, eligible])
            })
            .collect::<Vec<_>>()
    });
    let warnings: Vec<_> = report
        .warnings
        .iter()
        .map(|w| json!([w.code, w.count, w.label]))
        .collect();
    fingerprint(&json!({
        "kind": request.kind.as_db(),
        "target": request.target,
        "effective_date": request.effective_date.to_string(),
        "reason": request.reason,
        "proposal": request.proposal,
        "warnings": warnings,
        "effects": report.effects,
        "headcount": report.headcount,
        "steps": steps,
    }))
}

/// Stops a submission whose drafter saw something else, or did not confirm a warning that
/// asks for it. Returns the confirmed warnings.
pub(super) fn confirmed(
    check: &SubmitCheck,
    receipt: &str,
    report: &PreflightReport,
) -> Result<Vec<String>, PgOrgChangeError> {
    let (confirmed, open): (Vec<_>, Vec<_>) = report
        .warnings
        .iter()
        .filter(|w| w.acknowledge)
        .map(|w| w.code.clone())
        .partition(|code| check.acknowledged.contains(code));
    let Some(seen) = &check.receipt else {
        return Ok(confirmed);
    };
    if seen != receipt {
        return Err(KernelError::conflict(
            "the change or what it does differs from what was checked",
        )
        .with_code(console_orgchange_domain::CHECK_CHANGED)
        .into());
    }
    if !open.is_empty() {
        return Err(
            KernelError::conflict(format!("unconfirmed warnings: {}", open.join(", ")))
                .with_code(console_orgchange_domain::WARNING_UNACKNOWLEDGED)
                .into(),
        );
    }
    Ok(confirmed)
}

/// A line that cannot be planned stops the submission, so the check says so as a blocker.
pub(super) fn line_blocker(refusal: KernelError) -> Result<PreflightBlocker, PgOrgChangeError> {
    if refusal.kind == ErrorKind::Internal {
        return Err(refusal.into());
    }
    Ok(PreflightBlocker {
        code: refusal
            .code
            .unwrap_or("approval_line_unavailable")
            .to_owned(),
        label: refusal.message,
        dependent_kind: "approval_step".to_owned(),
        count: 1,
        people: Vec::new(),
    })
}
