// SPDX-License-Identifier: LicenseRef-Proprietary
use super::sources::{ProjectedItem, SourcePage, source_catalog};
use super::*;
use console_kernel_core::OrgId;
pub(super) use console_orgchange_adapter_postgres::StepDecisionScope;
use console_orgchange_adapter_postgres::step_decision_facts_in_tx;
use console_platform_authz::cedar_pbac::actions::{approval_document_list, org_change_step_decide};
use console_settings_adapter_postgres::resolve_in_tx;
use console_settings_domain::{SettingKey, SettingValue};
use sqlx::{Postgres, Row, Transaction};
use std::collections::BTreeMap;

type Tx<'a> = Transaction<'a, Postgres>;

pub(super) struct VisibleRow {
    pub id: Uuid,
    pub box_name: String,
    pub refusal: Option<String>,
    pub delegated: bool,
    pub tenant_read: bool,
}

/// Box membership of the submitted requests `scope` names: all of them, or one document.
pub(super) async fn visible(
    tx: &mut Tx<'_>,
    p: &Principal,
    scope: StepDecisionScope,
) -> Result<Vec<VisibleRow>, KernelError> {
    let rows = step_decision_facts_in_tx(tx, p.org_id, p.user_id, scope)
        .await
        .map_err(db)?;
    let (actor, org) = (p.user_id.to_string(), p.org_id.to_string());
    let mut visible = Vec::new();
    for row in rows {
        let refusal = org_change_step_decide::enforce(&actor, &org, &org, row.decision)
            .err()
            .filter(|_| !row.completed)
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
                    tenant_read: row.tenant_read,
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
         JOIN users a ON a.id = d.delegator_user_id AND a.org_id = d.org_id AND a.is_active \
         LEFT JOIN person_accounts_current u ON u.id = d.delegator_user_id AND u.org_id = d.org_id \
         WHERE d.org_id = $1 AND d.delegate_user_id = $2 \
           AND d.valid_from <= (now() AT TIME ZONE 'Asia/Seoul')::date \
           AND d.valid_to >= (now() AT TIME ZONE 'Asia/Seoul')::date \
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

const HYDRATE_SQL: &str = "\
WITH membership AS (SELECT * FROM unnest($2::uuid[], $3::text[], $4::text[], $10::bool[]) AS v(id,box,refusal,delegated)), \
eligible AS MATERIALIZED (SELECT r.id, r.org_id, r.code, r.kind, r.status, r.target_label, r.reason, r.effective_date, r.drafted_by, r.created_at, v.box, v.refusal, v.delegated \
  FROM membership v JOIN org_change_requests r ON r.id = v.id AND r.org_id = $1 \
  WHERE v.box = $11 AND ($5::text IS NULL OR strpos(lower(r.code || ' ' || r.target_label || ' ' || r.reason), lower($5)) > 0)), \
selected AS (SELECT * FROM eligible WHERE ($12::timestamptz IS NULL OR (created_at, id) < ($12, $13::uuid)) ORDER BY created_at DESC, id DESC LIMIT $14), \
wanted AS (SELECT *, true AS in_page FROM selected UNION ALL \
  SELECT e.*, false AS in_page FROM eligible e WHERE $15::uuid IS NOT NULL AND e.id = $15 AND NOT EXISTS (SELECT 1 FROM selected s WHERE s.id = e.id)) \
SELECT r.id, r.created_at, r.box, r.in_page, jsonb_build_object( \
  'id', 'org_change:' || r.id, 'box', r.box, 'title', r.target_label, 'summary', CASE WHEN r.reason = r.kind THEN '' ELSE r.reason END, \
  'document_no', r.code, 'decision_refusal', r.refusal, 'source', jsonb_build_object('key', 'org_change', 'label', $6::text), \
  'status', jsonb_build_object('key', r.status), 'requester', jsonb_build_object('id', r.drafted_by, 'name', u.display_name), \
  'requested_at', to_char(r.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'), \
  'due_at', CASE WHEN s.due_at IS NOT NULL THEN to_char(s.due_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') END, \
  'revision', (SELECT count(*) + 1 FROM org_change_events e WHERE e.org_id = r.org_id AND e.request_id = r.id), \
  'submission', lr.round, \
  'step_up_required', $7::bool, \
  'delegated_from', CASE WHEN r.box = 'pending' AND $8::jsonb IS NOT NULL \
    AND (r.delegated OR s.current_assigned_id = $9::uuid OR ($9::uuid IS NOT NULL AND $9::uuid = ANY(coalesce(s.current_eligible_ids, ARRAY[]::uuid[])))) THEN $8::jsonb END, \
  'facts', '[]'::jsonb, 'effective_date', r.effective_date, 'route', coalesce(s.route, '[]'::jsonb), \
  'viewer', jsonb_build_object('kind', 'org_change', 'id', r.id)) AS document \
FROM wanted r JOIN person_accounts_current u ON u.id = r.drafted_by AND u.org_id = r.org_id \
CROSS JOIN LATERAL (SELECT COALESCE(MAX(m.round), 1) AS round FROM org_change_approval_steps m WHERE m.org_id = r.org_id AND m.request_id = r.id) lr \
LEFT JOIN LATERAL ( \
  SELECT \
    (SELECT c.due_at FROM org_change_approval_steps c WHERE c.org_id = r.org_id AND c.request_id = r.id AND c.round = lr.round AND c.decision = 'PENDING' ORDER BY c.step_order ASC LIMIT 1) AS due_at, \
    (SELECT c.assigned_user_id FROM org_change_approval_steps c WHERE c.org_id = r.org_id AND c.request_id = r.id AND c.round = lr.round AND c.decision = 'PENDING' ORDER BY c.step_order ASC LIMIT 1) AS current_assigned_id, \
    (SELECT c.eligible_user_ids FROM org_change_approval_steps c WHERE c.org_id = r.org_id AND c.request_id = r.id AND c.round = lr.round AND c.decision = 'PENDING' ORDER BY c.step_order ASC LIMIT 1) AS current_eligible_ids, \
    jsonb_agg(jsonb_strip_nulls(jsonb_build_object( \
      'id', st.id, 'role_key', st.role_key, 'assignee', coalesce(d.display_name, a.display_name, ''), 'decision', st.decision, \
      'viewer_step', CASE WHEN coalesce(st.decided_by, st.assigned_user_id) = $16::uuid THEN true END, \
      'due_at', CASE WHEN st.due_at IS NOT NULL THEN to_char(st.due_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') END, \
      'decided_at', CASE WHEN st.decided_at IS NOT NULL THEN to_char(st.decided_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') END, \
      'acted_as_delegate_for', CASE WHEN st.acted_as_delegate_for IS NOT NULL THEN jsonb_build_object('id', st.acted_as_delegate_for, 'name', coalesce(del.display_name, '')) END, \
      'state', CASE WHEN st.decision IN ('REJECTED', 'RETURNED') THEN 'failed' WHEN st.decision <> 'PENDING' THEN 'done' \
        WHEN r.status = 'IN_APPROVAL' AND st.step_order = (SELECT min(n.step_order) FROM org_change_approval_steps n \
          WHERE n.org_id = r.org_id AND n.request_id = r.id AND n.round = lr.round AND n.decision = 'PENDING') THEN 'current' ELSE 'waiting' END \
    )) ORDER BY st.step_order) AS route \
  FROM org_change_approval_steps st \
  LEFT JOIN person_accounts_current d ON d.id = st.decided_by AND d.org_id = st.org_id \
  LEFT JOIN person_accounts_current a ON a.id = st.assigned_user_id AND a.org_id = st.org_id \
  LEFT JOIN person_accounts_current del ON del.id = st.acted_as_delegate_for AND del.org_id = st.org_id \
  WHERE st.org_id = r.org_id AND st.request_id = r.id AND st.round = lr.round \
) s ON true ORDER BY r.created_at DESC, r.id DESC";

pub(super) async fn page(
    tx: &mut Tx<'_>,
    p: &Principal,
    q: &ListQuery,
    after: Option<(OffsetDateTime, Uuid)>,
    visible: Vec<VisibleRow>,
) -> Result<SourcePage, KernelError> {
    let labels = source_catalog()?;
    if q.source.as_deref().is_some_and(|s| s != "org_change") || visible.is_empty() {
        return Ok(SourcePage::empty("org_change", labels.ko));
    }
    let search = q.q.as_deref().filter(|s| !s.trim().is_empty());
    let (mut ids, mut boxes, mut refusals, mut delegated_flags) = (
        Vec::with_capacity(visible.len()),
        Vec::with_capacity(visible.len()),
        Vec::with_capacity(visible.len()),
        Vec::with_capacity(visible.len()),
    );
    for row in visible {
        ids.push(row.id);
        boxes.push(row.box_name);
        refusals.push(row.refusal);
        delegated_flags.push(row.delegated);
    }
    let count_rows: Vec<(String, i64)> = sqlx::query_as(
        "WITH membership AS (SELECT * FROM unnest($2::uuid[], $3::text[]) AS v(id, box)) \
         SELECT v.box, count(*)::BIGINT FROM membership v \
         JOIN org_change_requests r ON r.id = v.id AND r.org_id = $1 \
         WHERE ($4::text IS NULL OR strpos(lower(r.code || ' ' || r.target_label || ' ' || r.reason), lower($4)) > 0) \
         GROUP BY v.box",
    )
    .bind(p.org_id.as_uuid())
    .bind(&ids)
    .bind(&boxes)
    .bind(search)
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;

    let mut box_counts: BTreeMap<&'static str, usize> = BOXES.into_iter().map(|b| (b, 0)).collect();
    for (box_name, count) in count_rows {
        if let Some(slot) = box_counts.get_mut(box_name.as_str()) {
            *slot = usize::try_from(count).unwrap_or(0);
        }
    }
    let in_box_count = box_counts.get(q.box_name.as_str()).copied().unwrap_or(0);
    if in_box_count == 0 {
        return Ok(SourcePage {
            source_key: "org_change",
            source_label: labels.ko,
            items: Vec::new(),
            focused: None,
            box_counts,
            in_box_count: 0,
        });
    }

    let step_up = step_up_required_in_tx(tx, p.org_id).await?;
    let delegator = active_delegator_in_tx(tx, p.org_id, *p.user_id.as_uuid()).await?;
    let delegator_id = delegator.as_ref().map(|(id, _)| *id);
    let delegator_json = delegator
        .as_ref()
        .map(|(id, name)| serde_json::json!({ "id": id, "name": name }));
    let focus_uuid = q
        .focus
        .as_deref()
        .and_then(|f| f.strip_prefix("org_change:"))
        .and_then(|raw| Uuid::parse_str(raw).ok());
    let limit_plus_one = i64::try_from(q.limit.unwrap_or(50).saturating_add(1)).unwrap_or(101);

    let rows = sqlx::query(HYDRATE_SQL)
        .bind(p.org_id.as_uuid())
        .bind(&ids)
        .bind(&boxes)
        .bind(&refusals)
        .bind(search)
        .bind(&labels.ko)
        .bind(step_up)
        .bind(delegator_json)
        .bind(delegator_id)
        .bind(&delegated_flags)
        .bind(&q.box_name)
        .bind(after.map(|(ts, _)| ts))
        .bind(after.map(|(_, id)| id))
        .bind(limit_plus_one)
        .bind(focus_uuid)
        .bind(p.user_id.as_uuid())
        .fetch_all(tx.as_mut())
        .await
        .map_err(db)?;

    let mut items = Vec::with_capacity(rows.len());
    let mut focused = None;
    for row in rows {
        let id: Uuid = row.try_get("id").map_err(db)?;
        let created_at: OffsetDateTime = row.try_get("created_at").map_err(db)?;
        let in_page: bool = row.try_get("in_page").map_err(db)?;
        let document: Value = row.try_get("document").map_err(db)?;
        if focus_uuid == Some(id) {
            focused = Some(document.clone());
        }
        if in_page {
            items.push(ProjectedItem {
                sort_at: created_at,
                sort_id: id,
                document,
            });
        }
    }
    Ok(SourcePage {
        source_key: "org_change",
        source_label: labels.ko,
        items,
        focused,
        box_counts,
        in_box_count,
    })
}

pub(super) async fn read_one(
    tx: &mut Tx<'_>,
    p: &Principal,
    row: VisibleRow,
) -> Result<Option<ProjectedItem>, KernelError> {
    let q = ListQuery {
        box_name: row.box_name.clone(),
        q: None,
        source: Some("org_change".into()),
        focus: None,
        cursor: None,
        limit: Some(1),
    };
    let mut pg = page(tx, p, &q, None, vec![row]).await?;
    Ok(pg.items.pop())
}
