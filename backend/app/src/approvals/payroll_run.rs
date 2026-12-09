// SPDX-License-Identifier: LicenseRef-Proprietary
//! Payroll run approval projection: access resolution and inbox list items.
use super::payroll_run_detail::build_projected_item;
use super::sources::{ProjectedItem, source_catalog};
use super::*;
use console_platform_authz::{
    access::{NodeKind, NodeRef},
    cedar_pbac::{actions::approval_document_list, visible::load_facts},
};
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};

type Tx<'a> = Transaction<'a, Postgres>;

struct PayrollAccess {
    read: bool,
    can_manage: bool,
    via_delegation: bool,
    delegator: Option<(Uuid, String)>,
}

async fn resolve_access(tx: &mut Tx<'_>, p: &Principal) -> Result<PayrollAccess, KernelError> {
    let access = load_facts(tx, p.org_id, *p.user_id.as_uuid())
        .await
        .map_err(db)?;
    if access
        .access_permissions(p.org_id, *p.user_id.as_uuid())
        .is_err()
    {
        return Ok(PayrollAccess {
            read: false,
            can_manage: false,
            via_delegation: false,
            delegator: None,
        });
    }
    let node = NodeRef {
        kind: NodeKind::Tenant,
        id: *p.org_id.as_uuid(),
    };
    let mut read = access.authorize("payroll_run_read", node).unwrap_or(false);
    let mut can_manage = access
        .authorize("payroll_run_manage", node)
        .unwrap_or(false);
    let mut via_delegation = false;
    let mut delegator = None;

    let allow_del: Option<bool> = sqlx::query_scalar(
        "SELECT allow_delegation FROM approval_policies \
         WHERE org_id = $1 AND doc_class = 'payroll_run' AND active = true \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(p.org_id.as_uuid())
    .fetch_optional(tx.as_mut())
    .await
    .map_err(db)?;

    if allow_del.unwrap_or(true) {
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT d.delegator_user_id, coalesce(u.display_name, '') \
             FROM approval_delegations d \
             LEFT JOIN person_accounts_current u ON u.id = d.delegator_user_id AND u.org_id = d.org_id \
             WHERE d.org_id = $1 AND d.delegate_user_id = $2 \
               AND d.valid_from <= CURRENT_DATE AND d.valid_to >= CURRENT_DATE \
               AND d.revoked_at IS NULL \
               AND (d.doc_classes IS NULL OR 'payroll_run' = ANY(d.doc_classes)) \
             ORDER BY d.created_at DESC",
        )
        .bind(p.org_id.as_uuid())
        .bind(p.user_id.as_uuid())
        .fetch_all(tx.as_mut())
        .await
        .map_err(db)?;
        for (del_id, del_name) in rows {
            let del_access = load_facts(tx, p.org_id, del_id).await.map_err(db)?;
            if del_access
                .authorize("payroll_run_manage", node)
                .unwrap_or(false)
            {
                delegator = Some((del_id, del_name));
                if !can_manage {
                    can_manage = true;
                    read = true;
                    via_delegation = true;
                }
                break;
            }
        }
    }
    Ok(PayrollAccess {
        read,
        can_manage,
        via_delegation,
        delegator,
    })
}

pub(super) async fn projected(
    tx: &mut Tx<'_>,
    p: &Principal,
    q: &ListQuery,
    only_id: Option<Uuid>,
) -> Result<Vec<ProjectedItem>, KernelError> {
    if q.source.as_deref().is_some_and(|s| s != "payroll") {
        return Ok(Vec::new());
    }
    let perm = resolve_access(tx, p).await?;
    if !perm.read {
        return Ok(Vec::new());
    }
    let labels = source_catalog()?;
    let delegator_id = perm.delegator.as_ref().map(|(id, _)| *id);
    let delegator_json = perm
        .delegator
        .as_ref()
        .map(|(id, name)| json!({ "id": id, "name": name }));

    let rows = sqlx::query(
        "SELECT r.id, r.source_label, r.status, r.period_start, r.period_end, r.pay_date, \
           to_char(r.attribution_month, 'YYYY-MM') AS attribution_month, \
           r.submitted_by, coalesce(su.display_name, '') AS submitter_name, \
           coalesce(r.submitted_at, r.created_at) AS sort_at, \
           coalesce(r.decision_reason, '') AS summary, \
           (d.maker_person IS NOT NULL AND d.checker_person IS NOT NULL AND coalesce(prior.bound, true)) AS bound, \
           coalesce(d.maker_person = d.checker_person, false) AS same_submitter, \
           coalesce(prior.repeated, false) AS participant, \
           (SELECT count(*) FROM payroll_draft_lines l WHERE l.org_id = r.org_id AND l.run_id = r.id) AS headcount, \
           calc.gross_sum, calc.deductions_sum, calc.net_sum, \
           steps.route, steps.due_at, steps.current_assigned_id, steps.decided_count, steps.last_decision \
         FROM payroll_draft_runs r \
         LEFT JOIN person_accounts_current su ON su.id = r.submitted_by AND su.org_id = r.org_id \
         CROSS JOIN LATERAL public.console_decision_people($1, r.submitted_by, $2) d \
         LEFT JOIN LATERAL ( \
           SELECT bool_and(h.maker_person IS NOT NULL AND h.checker_person IS NOT NULL) AS bound, \
                  bool_or(s.decided_by = $2 OR h.maker_person = h.checker_person) AS repeated \
           FROM payroll_run_approval_steps s \
           CROSS JOIN LATERAL public.console_decision_people($1, s.decided_by, $2) h \
           WHERE s.org_id = r.org_id AND s.run_id = r.id AND s.decision <> 'PENDING' \
         ) prior ON true \
         LEFT JOIN LATERAL ( \
           SELECT SUM(c.gross_won)::BIGINT AS gross_sum, \
                  SUM(c.total_deductions_won)::BIGINT AS deductions_sum, \
                  SUM(c.net_won)::BIGINT AS net_sum \
           FROM payroll_current_line_calculations c WHERE c.run_id = r.id \
         ) calc ON true \
         LEFT JOIN LATERAL ( \
           SELECT \
             (SELECT s.due_at FROM payroll_run_approval_steps s WHERE s.org_id = r.org_id AND s.run_id = r.id AND s.decision = 'PENDING' AND s.step_kind IN ('APPROVE','AGREE') ORDER BY s.step_order ASC LIMIT 1) AS due_at, \
             (SELECT s.assigned_user_id FROM payroll_run_approval_steps s WHERE s.org_id = r.org_id AND s.run_id = r.id AND s.decision = 'PENDING' AND s.step_kind IN ('APPROVE','AGREE') ORDER BY s.step_order ASC LIMIT 1) AS current_assigned_id, \
             (SELECT count(*) FROM payroll_run_approval_steps s WHERE s.org_id = r.org_id AND s.run_id = r.id AND s.decision <> 'PENDING') AS decided_count, \
             (SELECT s.decision FROM payroll_run_approval_steps s WHERE s.org_id = r.org_id AND s.run_id = r.id AND s.decision <> 'PENDING' ORDER BY s.decided_at DESC NULLS LAST, s.step_order DESC LIMIT 1) AS last_decision, \
             jsonb_agg(jsonb_strip_nulls(jsonb_build_object( \
               'id', st.id, \
               'role_key', st.role_key, \
               'step_kind', st.step_kind, \
               'assignee', coalesce(decu.display_name, assu.display_name, ''), \
               'decision', st.decision, \
               'due_at', CASE WHEN st.due_at IS NOT NULL THEN to_char(st.due_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') END, \
               'decided_at', CASE WHEN st.decided_at IS NOT NULL THEN to_char(st.decided_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') END, \
               'acted_as_delegate_for', CASE WHEN st.acted_as_delegate_for IS NOT NULL THEN jsonb_build_object('id', st.acted_as_delegate_for, 'name', coalesce(delu.display_name, '')) END, \
               'state', CASE \
                 WHEN st.decision IN ('REJECTED', 'RETURNED') THEN 'failed' \
                 WHEN st.decision <> 'PENDING' THEN 'done' \
                 WHEN r.status = 'SUBMITTED' AND st.step_kind IN ('APPROVE','AGREE') AND st.step_order = (SELECT min(n.step_order) FROM payroll_run_approval_steps n WHERE n.org_id = r.org_id AND n.run_id = r.id AND n.decision = 'PENDING' AND n.step_kind IN ('APPROVE','AGREE')) THEN 'current' \
                 ELSE 'waiting' END \
             )) ORDER BY st.step_order) AS route \
           FROM payroll_run_approval_steps st \
           LEFT JOIN person_accounts_current decu ON decu.id = st.decided_by AND decu.org_id = st.org_id \
           LEFT JOIN person_accounts_current assu ON assu.id = st.assigned_user_id AND assu.org_id = st.org_id \
           LEFT JOIN person_accounts_current delu ON delu.id = st.acted_as_delegate_for AND delu.org_id = st.org_id \
           WHERE st.org_id = r.org_id AND st.run_id = r.id \
         ) steps ON true \
         WHERE r.org_id = $1 \
           AND r.submitted_by IS NOT NULL \
           AND r.status IN ('SUBMITTED', 'APPROVED', 'REJECTED', 'SCHEDULED', 'PAID', 'ISSUED') \
           AND ($3::uuid IS NULL OR r.id = $3) \
           AND ($4::text IS NULL OR strpos(lower(r.source_label || ' ' || coalesce(to_char(r.attribution_month,'YYYY-MM'), '') || ' ' || r.id::text), lower($4)) > 0)",
    )
    .bind(p.org_id.as_uuid())
    .bind(p.user_id.as_uuid())
    .bind(only_id)
    .bind(q.q.as_deref().filter(|s| !s.trim().is_empty()))
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;

    let actor = p.user_id.to_string();
    let org = p.org_id.to_string();
    let mut out = Vec::new();
    for row in &rows {
        let run_status: String = row.try_get("status").map_err(db)?;
        let submitted_by: Uuid = row.try_get("submitted_by").map_err(db)?;
        let bound: bool = row.try_get("bound").map_err(db)?;
        let same_submitter: bool = row.try_get("same_submitter").map_err(db)?;
        let participant: bool = row.try_get("participant").map_err(db)?;
        let completed = run_status != "SUBMITTED";
        let refusal = (!completed && !bound).then(|| "payroll.refuse.identity_unbound".to_owned());
        let list_facts = approval_document_list::Facts {
            read: perm.read,
            requester: submitted_by == *p.user_id.as_uuid(),
            participant,
            can_review: perm.can_manage && !same_submitter,
            completed,
        };
        for box_name in BOXES {
            if approval_document_list::decide(&actor, &org, &org, list_facts, box_name)
                .map_err(db)?
            {
                out.push(build_projected_item(
                    row,
                    box_name,
                    &labels.payroll.ko,
                    refusal.as_deref(),
                    delegator_id,
                    delegator_json.as_ref(),
                    perm.via_delegation,
                )?);
            }
        }
    }
    Ok(out)
}
