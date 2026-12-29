// SPDX-License-Identifier: LicenseRef-Proprietary
//! Payroll run approval projection: bounded two-phase keyset pagination for
//! inbox list and detail reads.
#[path = "payroll_run_access.rs"]
mod access;

use self::access::{evaluate_facts, resolve_access};
use super::payroll_run_detail::{build_projected_item, step_up_required_in_tx};
use super::sources::{ProjectedItem, SourcePage, source_catalog};
use super::*;
use console_platform_authz::cedar_pbac::actions::approval_document_list;
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use std::collections::{BTreeMap, HashMap};

type Tx<'a> = Transaction<'a, Postgres>;

const PHASE1_SCAN_SQL: &str = concat!(
    "\
SELECT r.id, r.status, r.submitted_by, r.pay_group_id, \
       COALESCE(r.submitted_at, r.created_at) AS sort_at, \
       (d.maker_person IS NOT NULL AND d.checker_person IS NOT NULL AND COALESCE(cur.bound, true)) AS bound, \
       COALESCE(d.maker_person = d.checker_person, false) AS same_submitter, \
       COALESCE(cur.repeated, false) AS current_round_repeated, \
       COALESCE(any_r.participant, false) AS any_round_participant, \
       pending_step.assigned_user_id AS current_assigned_id, \
       pending_step.eligible_user_ids AS current_eligible_ids, \
       pending_step.role_key AS current_role_key, \
       (SELECT g.legal_entity_id FROM pay_groups g \
         WHERE g.org_id = r.org_id AND g.id = r.pay_group_id) AS pay_group_entity_id \
FROM payroll_draft_runs r \
CROSS JOIN LATERAL public.console_decision_people($1, r.submitted_by, $2) d \
LEFT JOIN LATERAL ( \
  SELECT bool_and(h.maker_person IS NOT NULL AND h.checker_person IS NOT NULL) AS bound, \
         bool_or(s.decided_by = $2 OR h.maker_person = h.checker_person) AS repeated \
  FROM payroll_run_approval_steps s \
  CROSS JOIN LATERAL public.console_decision_people($1, s.decided_by, $2) h \
  WHERE s.org_id = r.org_id AND s.run_id = r.id AND s.decision <> 'PENDING' \
    AND s.round = (SELECT COALESCE(MAX(m.round), 1) FROM payroll_run_approval_steps m \
                   WHERE m.org_id = r.org_id AND m.run_id = r.id) \
) cur ON true \
LEFT JOIN LATERAL ( \
  SELECT s.assigned_user_id, s.eligible_user_ids, s.role_key \
  FROM payroll_run_approval_steps s \
  WHERE s.org_id = r.org_id AND s.run_id = r.id AND s.decision = 'PENDING' \
    AND s.step_kind IN ('APPROVE', 'AGREE') \
    AND s.round = (SELECT COALESCE(MAX(m.round), 1) FROM payroll_run_approval_steps m \
                   WHERE m.org_id = r.org_id AND m.run_id = r.id) \
  ORDER BY s.step_order ASC LIMIT 1 \
) pending_step ON true \
LEFT JOIN LATERAL ( \
  SELECT bool_or(s.decided_by = $2 OR h.maker_person = h.checker_person) AS participant \
  FROM payroll_run_approval_steps s \
  CROSS JOIN LATERAL public.console_decision_people($1, s.decided_by, $2) h \
  WHERE s.org_id = r.org_id AND s.run_id = r.id AND s.decision <> 'PENDING' \
) any_r ON true \
WHERE r.org_id = $1 AND r.submitted_by IS NOT NULL \
  AND r.status IN ('SUBMITTED', 'APPROVED', 'REJECTED', 'DISBURSEMENT_SCHEDULED', 'PAID', 'ISSUED') \
  AND (r.pay_group_id IS NULL OR r.pay_group_id = ANY($5::uuid[])) \
  AND ($3::uuid IS NULL OR r.id = $3) \
  AND ($4::text IS NULL OR strpos(lower(r.source_label || ' ' || ",
    console_payroll_adapter_postgres::run_name!("r"),
    " || ' ' || coalesce(to_char(r.attribution_month,'YYYY-MM'), '') || ' ' || r.id::text), lower($4)) > 0) \
ORDER BY COALESCE(r.submitted_at, r.created_at) DESC, r.id DESC"
);

const PHASE2_HYDRATE_SQL: &str = concat!(
    "\
SELECT r.id, r.source_label, r.status, r.period_start, r.period_end, r.pay_date, \
       to_char(r.attribution_month, 'YYYY-MM') AS attribution_month, \
       r.submitted_by, coalesce(su.display_name, '') AS submitter_name, \
       COALESCE(r.submitted_at, r.created_at) AS sort_at, \
       coalesce(r.decision_reason, '') AS summary, \
       (SELECT jsonb_build_object('pay_group', g.name, 'month', to_char(r.attribution_month, 'YYYY-MM'), 'kind', r.kind) \
          FROM pay_groups g WHERE g.org_id = r.org_id AND g.id = r.pay_group_id) AS pay_run, \
       (SELECT count(*) FROM payroll_draft_lines l WHERE l.org_id = r.org_id AND l.run_id = r.id AND l.calculation_status <> 'VOID') AS headcount, \
       calc.gross_sum, calc.deductions_sum, calc.net_sum, calc.provisional_lines, \
       overtime.people AS overtime_people, overtime.minutes AS overtime_minutes, \
       steps.route, steps.due_at, steps.current_assigned_id, steps.current_eligible_ids, \
       steps.revision, lr.round AS submission, steps.last_decision \
FROM payroll_draft_runs r \
LEFT JOIN person_accounts_current su ON su.id = r.submitted_by AND su.org_id = r.org_id \
LEFT JOIN LATERAL ( \
  SELECT SUM(c.gross_won)::BIGINT AS gross_sum, \
         SUM(c.total_deductions_won)::BIGINT AS deductions_sum, \
         SUM(c.net_won)::BIGINT AS net_sum, \
         count(*) FILTER (WHERE cardinality(c.provisional_rate_codes) > 0) AS provisional_lines \
  FROM payroll_draft_lines l JOIN ",
    console_payroll_adapter_postgres::calculation_in_force!("r.id"),
    " \
  WHERE l.org_id = r.org_id AND l.run_id = r.id \
) calc ON true \
LEFT JOIN LATERAL (",
    console_payroll_adapter_postgres::overtime_without_pay!("r.id"),
    ") overtime ON true \
CROSS JOIN LATERAL (SELECT COALESCE(MAX(m.round), 1) AS round FROM payroll_run_approval_steps m WHERE m.org_id = r.org_id AND m.run_id = r.id) lr \
LEFT JOIN LATERAL ( \
  SELECT \
    (SELECT s.due_at FROM payroll_run_approval_steps s WHERE s.org_id = r.org_id AND s.run_id = r.id \
       AND s.round = lr.round AND s.decision = 'PENDING' AND s.step_kind IN ('APPROVE','AGREE') ORDER BY s.step_order ASC LIMIT 1) AS due_at, \
    (SELECT s.assigned_user_id FROM payroll_run_approval_steps s WHERE s.org_id = r.org_id AND s.run_id = r.id \
       AND s.round = lr.round AND s.decision = 'PENDING' AND s.step_kind IN ('APPROVE','AGREE') ORDER BY s.step_order ASC LIMIT 1) AS current_assigned_id, \
    (SELECT s.eligible_user_ids FROM payroll_run_approval_steps s WHERE s.org_id = r.org_id AND s.run_id = r.id \
       AND s.round = lr.round AND s.decision = 'PENDING' AND s.step_kind IN ('APPROVE','AGREE') ORDER BY s.step_order ASC LIMIT 1) AS current_eligible_ids, \
    (SELECT count(*) FROM payroll_run_approval_steps s WHERE s.org_id = r.org_id AND s.run_id = r.id AND s.decision <> 'PENDING') + lr.round AS revision, \
    (SELECT s.decision FROM payroll_run_approval_steps s WHERE s.org_id = r.org_id AND s.run_id = r.id \
       AND s.round = lr.round AND s.decision <> 'PENDING' ORDER BY s.decided_at DESC NULLS LAST, s.step_order DESC LIMIT 1) AS last_decision, \
    jsonb_agg(jsonb_strip_nulls(jsonb_build_object( \
      'id', st.id, 'role_key', st.role_key, 'step_kind', st.step_kind, \
      'assignee', coalesce(decu.display_name, assu.display_name, ''), 'decision', st.decision, \
      'due_at', CASE WHEN st.due_at IS NOT NULL THEN to_char(st.due_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') END, \
      'decided_at', CASE WHEN st.decided_at IS NOT NULL THEN to_char(st.decided_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') END, \
      'acted_as_delegate_for', CASE WHEN st.acted_as_delegate_for IS NOT NULL THEN jsonb_build_object('id', st.acted_as_delegate_for, 'name', coalesce(delu.display_name, '')) END, \
      'state', CASE \
        WHEN st.decision IN ('REJECTED', 'RETURNED') THEN 'failed' \
        WHEN st.decision <> 'PENDING' THEN 'done' \
        WHEN r.status = 'SUBMITTED' AND st.step_kind IN ('APPROVE','AGREE') AND st.step_order = ( \
          SELECT min(n.step_order) FROM payroll_run_approval_steps n \
          WHERE n.org_id = r.org_id AND n.run_id = r.id AND n.round = lr.round AND n.decision = 'PENDING' AND n.step_kind IN ('APPROVE','AGREE') \
        ) THEN 'current' ELSE 'waiting' END \
    )) ORDER BY st.step_order) AS route \
  FROM payroll_run_approval_steps st \
  LEFT JOIN person_accounts_current decu ON decu.id = st.decided_by AND decu.org_id = st.org_id \
  LEFT JOIN person_accounts_current assu ON assu.id = st.assigned_user_id AND assu.org_id = st.org_id \
  LEFT JOIN person_accounts_current delu ON delu.id = st.acted_as_delegate_for AND delu.org_id = st.org_id \
  WHERE st.org_id = r.org_id AND st.run_id = r.id AND st.round = lr.round \
) steps ON true \
WHERE r.org_id = $1 AND r.id = ANY($2::uuid[])"
);

pub(super) async fn page(
    tx: &mut Tx<'_>,
    p: &Principal,
    q: &ListQuery,
    after: Option<(OffsetDateTime, Uuid)>,
) -> Result<SourcePage, KernelError> {
    let labels = source_catalog()?;
    if q.source.as_deref().is_some_and(|s| s != "payroll") {
        return Ok(SourcePage::empty("payroll", labels.payroll.ko));
    }
    let perm = resolve_access(tx, p, None).await?;
    if !perm.read {
        return Ok(SourcePage::empty("payroll", labels.payroll.ko));
    }
    let search = q.q.as_deref().filter(|s| !s.trim().is_empty());
    let scan_rows = sqlx::query(PHASE1_SCAN_SQL)
        .bind(p.org_id.as_uuid())
        .bind(p.user_id.as_uuid())
        .bind(None::<Uuid>)
        .bind(search)
        .bind(&perm.read_groups)
        .fetch_all(tx.as_mut())
        .await
        .map_err(db)?;

    let (actor, org) = (p.user_id.to_string(), p.org_id.to_string());
    let limit_plus_one = q.limit.unwrap_or(50).saturating_add(1);
    let focus_uuid = q
        .focus
        .as_deref()
        .and_then(|f| f.strip_prefix("payroll_run:"))
        .and_then(|raw| Uuid::parse_str(raw).ok());
    let mut box_counts: BTreeMap<&'static str, usize> = BOXES.into_iter().map(|b| (b, 0)).collect();
    type Pick = (Uuid, Option<String>, Option<(Uuid, String)>);
    let mut selected: Vec<Pick> = Vec::new();
    let mut focused_pick: Option<Pick> = None;

    for row in &scan_rows {
        let id: Uuid = row.try_get("id").map_err(db)?;
        let sort_at: OffsetDateTime = row.try_get("sort_at").map_err(db)?;
        let (facts, refusal, acting_for) = evaluate_facts(row, p, &perm)?;
        for box_name in BOXES {
            if approval_document_list::decide(&actor, &org, &org, facts, box_name).map_err(db)? {
                if let Some(slot) = box_counts.get_mut(box_name) {
                    *slot += 1;
                }
                if box_name == q.box_name {
                    if focus_uuid == Some(id) {
                        focused_pick = Some((id, refusal.clone(), acting_for.clone()));
                    }
                    if selected.len() < limit_plus_one
                        && after.is_none_or(|(a_at, a_id)| (sort_at, id) < (a_at, a_id))
                    {
                        selected.push((id, refusal.clone(), acting_for.clone()));
                    }
                }
            }
        }
    }
    let in_box_count = box_counts.get(q.box_name.as_str()).copied().unwrap_or(0);
    let mut wanted_ids: Vec<Uuid> = selected.iter().map(|(id, ..)| *id).collect();
    if let Some((fid, ..)) = focused_pick
        && !wanted_ids.contains(&fid)
    {
        wanted_ids.push(fid);
    }
    if wanted_ids.is_empty() {
        return Ok(SourcePage {
            source_key: "payroll",
            source_label: labels.payroll.ko,
            items: Vec::new(),
            focused: None,
            box_counts,
            in_box_count,
        });
    }

    let step_up_required = step_up_required_in_tx(tx, p.org_id).await?;
    let hydrated_rows = sqlx::query(PHASE2_HYDRATE_SQL)
        .bind(p.org_id.as_uuid())
        .bind(&wanted_ids)
        .fetch_all(tx.as_mut())
        .await
        .map_err(db)?;
    let by_id: HashMap<Uuid, sqlx::postgres::PgRow> = hydrated_rows
        .into_iter()
        .map(|r| Ok((r.try_get::<Uuid, _>("id").map_err(db)?, r)))
        .collect::<Result<_, KernelError>>()?;
    let mut items = Vec::with_capacity(selected.len());
    for (id, refusal, acting_for) in selected {
        if let Some(row) = by_id.get(&id) {
            let (item, _) = build_projected_item(
                row,
                &q.box_name,
                &labels.payroll.ko,
                refusal.as_deref(),
                step_up_required,
                acting_for
                    .map(|(id, name)| json!({ "id": id, "name": name }))
                    .as_ref(),
            )?;
            items.push(item);
        }
    }
    let focused = if let Some((fid, refusal, acting_for)) = focused_pick
        && let Some(row) = by_id.get(&fid)
    {
        let (item, _) = build_projected_item(
            row,
            &q.box_name,
            &labels.payroll.ko,
            refusal.as_deref(),
            step_up_required,
            acting_for
                .map(|(id, name)| json!({ "id": id, "name": name }))
                .as_ref(),
        )?;
        Some(item.document)
    } else {
        None
    };
    Ok(SourcePage {
        source_key: "payroll",
        source_label: labels.payroll.ko,
        items,
        focused,
        box_counts,
        in_box_count,
    })
}

pub(super) async fn read_one(
    tx: &mut Tx<'_>,
    p: &Principal,
    id: Uuid,
) -> Result<Option<(ProjectedItem, bool)>, KernelError> {
    let perm = resolve_access(tx, p, Some(id)).await?;
    if !perm.read {
        return Ok(None);
    }
    let Some(scan) = sqlx::query(PHASE1_SCAN_SQL)
        .bind(p.org_id.as_uuid())
        .bind(p.user_id.as_uuid())
        .bind(Some(id))
        .bind(None::<&str>)
        .bind(&perm.read_groups)
        .fetch_optional(tx.as_mut())
        .await
        .map_err(db)?
    else {
        return Ok(None);
    };
    let (facts, refusal, acting_for) = evaluate_facts(&scan, p, &perm)?;
    let (actor, org) = (p.user_id.to_string(), p.org_id.to_string());
    let mut matched_box = None;
    for box_name in BOXES {
        if approval_document_list::decide(&actor, &org, &org, facts, box_name).map_err(db)? {
            matched_box = Some(box_name);
            break;
        }
    }
    let Some(box_name) = matched_box else {
        return Ok(None);
    };
    let step_up_required = step_up_required_in_tx(tx, p.org_id).await?;
    let Some(hydrated) = sqlx::query(PHASE2_HYDRATE_SQL)
        .bind(p.org_id.as_uuid())
        .bind(vec![id])
        .fetch_optional(tx.as_mut())
        .await
        .map_err(db)?
    else {
        return Ok(None);
    };
    let labels = source_catalog()?;
    Ok(Some(build_projected_item(
        &hydrated,
        box_name,
        &labels.payroll.ko,
        refusal.as_deref(),
        step_up_required,
        acting_for
            .map(|(id, name)| json!({ "id": id, "name": name }))
            .as_ref(),
    )?))
}
