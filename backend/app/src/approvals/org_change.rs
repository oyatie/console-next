// SPDX-License-Identifier: LicenseRef-Proprietary
use super::sources::{ProjectedItem, source_catalog};
use super::*;
use console_kernel_core::OrgId;
use console_orgchange_adapter_postgres::{StepDecisionScope, step_decision_facts_in_tx};
use console_platform_authz::cedar_pbac::actions::{approval_document_list, org_change_step_decide};
use console_settings_adapter_postgres::resolve_in_tx;
use console_settings_domain::{SettingKey, SettingValue};
use sqlx::{Postgres, Row, Transaction};

type Tx<'a> = Transaction<'a, Postgres>;

pub(super) struct VisibleRow {
    pub id: Uuid,
    pub box_name: String,
    pub refusal: Option<String>,
    pub delegated: bool,
}

// One fact snapshot feeds list membership, counts, facets, focus and links.
pub(super) async fn visible(
    tx: &mut Tx<'_>,
    p: &Principal,
) -> Result<Vec<VisibleRow>, KernelError> {
    let rows = step_decision_facts_in_tx(tx, p.org_id, p.user_id, StepDecisionScope::Submitted)
        .await
        .map_err(db)?;
    let actor = p.user_id.to_string();
    let org = p.org_id.to_string();
    let mut visible = Vec::new();
    for row in rows {
        let refusal = org_change_step_decide::enforce(&actor, &org, &org, row.decision)
            .err()
            .filter(|_| !row.completed)
            // A refusal without a code is still a refusal: the read offers nothing.
            .map(|error| {
                error
                    .code
                    .unwrap_or("approval_decision_unavailable")
                    .to_owned()
            });
        let facts = row.approval_list_facts();
        for box_name in BOXES {
            if approval_document_list::decide(&actor, &org, &org, facts, box_name).map_err(db)? {
                visible.push(VisibleRow {
                    id: row.id,
                    box_name: box_name.to_owned(),
                    refusal: refusal.clone().filter(|_| box_name == "pending"),
                    delegated: row.delegated,
                });
            }
        }
    }
    Ok(visible)
}

pub(super) async fn allow_return_in_tx(tx: &mut Tx<'_>, org: OrgId) -> Result<bool, KernelError> {
    let allowed: Option<bool> = sqlx::query_scalar(
        "SELECT allow_return FROM approval_policies \
         WHERE org_id = $1 AND doc_class = 'org_structure' AND active = true \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(org.as_uuid())
    .fetch_optional(tx.as_mut())
    .await
    .map_err(db)?;
    Ok(allowed.unwrap_or(true))
}

pub(super) async fn step_up_required_in_tx(
    tx: &mut Tx<'_>,
    org: OrgId,
) -> Result<bool, KernelError> {
    let now: OffsetDateTime = sqlx::query_scalar("SELECT now()")
        .fetch_one(tx.as_mut())
        .await
        .map_err(db)?;
    let resolved = resolve_in_tx(
        tx.as_mut(),
        org,
        &[SettingKey::ApprovalStepUpOrgStructure],
        None,
        now,
    )
    .await
    .map_err(db)?;
    Ok(matches!(
        resolved.get(&SettingKey::ApprovalStepUpOrgStructure),
        Some(Ok(v)) if matches!(v.value, SettingValue::Bool(true))
    ))
}

async fn active_delegator_in_tx(
    tx: &mut Tx<'_>,
    org: OrgId,
    actor: Uuid,
) -> Result<Option<(Uuid, String)>, KernelError> {
    sqlx::query_as(
        "SELECT d.delegator_user_id, coalesce(u.display_name, '') \
         FROM approval_delegations d \
         LEFT JOIN person_accounts_current u ON u.id = d.delegator_user_id AND u.org_id = d.org_id \
         WHERE d.org_id = $1 AND d.delegate_user_id = $2 \
           AND d.valid_from <= CURRENT_DATE AND d.valid_to >= CURRENT_DATE \
           AND d.revoked_at IS NULL \
           AND (d.doc_classes IS NULL OR 'org_structure' = ANY(d.doc_classes)) \
         ORDER BY d.created_at DESC LIMIT 1",
    )
    .bind(org.as_uuid())
    .bind(actor)
    .fetch_optional(tx.as_mut())
    .await
    .map_err(db)
}

pub(super) async fn projected(
    tx: &mut Tx<'_>,
    p: &Principal,
    q: &ListQuery,
    visible: Vec<VisibleRow>,
) -> Result<Vec<ProjectedItem>, KernelError> {
    if q.source.as_deref().is_some_and(|s| s != "org_change") || visible.is_empty() {
        return Ok(Vec::new());
    }
    let labels = source_catalog()?;
    let step_up = step_up_required_in_tx(tx, p.org_id).await?;
    let delegator = active_delegator_in_tx(tx, p.org_id, *p.user_id.as_uuid()).await?;
    let delegator_id = delegator.as_ref().map(|(id, _)| *id);
    let delegator_json = delegator
        .as_ref()
        .map(|(id, name)| serde_json::json!({ "id": id, "name": name }));

    let mut ids = Vec::with_capacity(visible.len());
    let mut boxes = Vec::with_capacity(visible.len());
    let mut refusals = Vec::with_capacity(visible.len());
    let mut delegated_flags = Vec::with_capacity(visible.len());
    for row in visible {
        ids.push(row.id);
        boxes.push(row.box_name);
        refusals.push(row.refusal);
        delegated_flags.push(row.delegated);
    }

    let rows = sqlx::query(
        "WITH membership AS (SELECT * FROM unnest($2::uuid[], $3::text[], $4::text[], $10::bool[]) AS v(id,box,refusal,delegated)) \
         SELECT r.id, r.created_at, v.box, \
           jsonb_build_object( \
             'id', 'org_change:' || r.id, \
             'box', v.box, \
             'title', r.target_label, \
             'summary', CASE WHEN r.reason = r.kind THEN '' ELSE r.reason END, \
             'document_no', r.code, \
             'decision_refusal', v.refusal, \
             'source', jsonb_build_object('key', 'org_change', 'label', $6::text), \
             'status', jsonb_build_object('key', r.status), \
             'requester', jsonb_build_object('id', r.drafted_by, 'name', u.display_name), \
             'requested_at', to_char(r.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'), \
             'due_at', CASE WHEN s.due_at IS NOT NULL THEN to_char(s.due_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') END, \
             'revision', (SELECT count(*) + 1 FROM org_change_events e WHERE e.org_id = r.org_id AND e.request_id = r.id), \
             'step_up_required', $7::bool, \
             'delegated_from', CASE WHEN v.box = 'pending' AND $8::jsonb IS NOT NULL AND (v.delegated OR s.current_assigned_id = $9::uuid) THEN $8::jsonb END, \
             'facts', '[]'::jsonb, \
             'effective_date', r.effective_date, \
             'route', coalesce(s.route, '[]'::jsonb), \
             'viewer', jsonb_build_object('kind', 'org_change', 'id', r.id) \
           ) AS document \
         FROM membership v \
         JOIN org_change_requests r ON r.id = v.id AND r.org_id = $1 \
         JOIN person_accounts_current u ON u.id = r.drafted_by AND u.org_id = r.org_id \
         LEFT JOIN LATERAL ( \
           SELECT \
             (SELECT c.due_at FROM org_change_approval_steps c WHERE c.org_id = r.org_id AND c.request_id = r.id AND c.decision = 'PENDING' ORDER BY c.step_order ASC LIMIT 1) AS due_at, \
             (SELECT c.assigned_user_id FROM org_change_approval_steps c WHERE c.org_id = r.org_id AND c.request_id = r.id AND c.decision = 'PENDING' ORDER BY c.step_order ASC LIMIT 1) AS current_assigned_id, \
             jsonb_agg(jsonb_strip_nulls(jsonb_build_object( \
               'id', st.id, \
               'role_key', st.role_key, \
               'assignee', coalesce(d.display_name, a.display_name, ''), \
               'decision', st.decision, \
               'due_at', CASE WHEN st.due_at IS NOT NULL THEN to_char(st.due_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') END, \
               'decided_at', CASE WHEN st.decided_at IS NOT NULL THEN to_char(st.decided_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') END, \
               'acted_as_delegate_for', CASE WHEN st.acted_as_delegate_for IS NOT NULL THEN jsonb_build_object('id', st.acted_as_delegate_for, 'name', coalesce(del.display_name, '')) END, \
               'state', CASE \
                 WHEN st.decision IN ('REJECTED', 'RETURNED') THEN 'failed' \
                 WHEN st.decision <> 'PENDING' THEN 'done' \
                 WHEN r.status = 'IN_APPROVAL' AND st.step_order = (SELECT min(n.step_order) FROM org_change_approval_steps n WHERE n.org_id = r.org_id AND n.request_id = r.id AND n.decision = 'PENDING') THEN 'current' \
                 ELSE 'waiting' END \
             )) ORDER BY st.step_order) AS route \
           FROM org_change_approval_steps st \
           LEFT JOIN person_accounts_current d ON d.id = st.decided_by AND d.org_id = st.org_id \
           LEFT JOIN person_accounts_current a ON a.id = st.assigned_user_id AND a.org_id = st.org_id \
           LEFT JOIN person_accounts_current del ON del.id = st.acted_as_delegate_for AND del.org_id = st.org_id \
           WHERE st.org_id = r.org_id AND st.request_id = r.id \
         ) s ON true \
         WHERE ($5::text IS NULL OR strpos(lower(r.code || ' ' || r.target_label || ' ' || r.reason), lower($5)) > 0)",
    )
    .bind(p.org_id.as_uuid())
    .bind(ids)
    .bind(boxes)
    .bind(refusals)
    .bind(q.q.as_deref().filter(|s| !s.trim().is_empty()))
    .bind(&labels.ko)
    .bind(step_up)
    .bind(delegator_json)
    .bind(delegator_id)
    .bind(delegated_flags)
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let id: Uuid = row.try_get("id").map_err(db)?;
        let created_at: OffsetDateTime = row.try_get("created_at").map_err(db)?;
        let box_name: String = row.try_get("box").map_err(db)?;
        let document: Value = row.try_get("document").map_err(db)?;
        out.push(ProjectedItem {
            id: format!("org_change:{id}"),
            source_key: "org_change",
            source_label: labels.ko.clone(),
            box_name,
            sort_at: created_at,
            sort_id: id,
            document,
        });
    }
    Ok(out)
}
