// SPDX-License-Identifier: LicenseRef-Proprietary
//! Both statutory panels and dossiers use compliance's filing window calculation.
use crate::HrError;
use console_compliance_domain::statutory::StatutoryRegister;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

pub(crate) async fn refresh_many(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    cases: &[Uuid],
    register: &StatutoryRegister,
) -> Result<(), HrError> {
    if cases.is_empty() {
        return Ok(());
    }
    // The exits still to come are found first, by key: joined to the items of a transaction that has
    // just opened thousands of cases, each item read every one of them.
    sqlx::query("UPDATE lifecycle_case_items i SET status='PENDING_TRIGGER',status_code=NULL,version=i.version+1 \
      WHERE i.org_id=$1 AND i.case_id=ANY(ARRAY(SELECT c.id FROM lifecycle_cases c \
        CROSS JOIN LATERAL (SELECT l.state FROM employee_exit_cases x JOIN employee_lifecycle_events l \
          ON l.org_id=x.org_id AND l.id=x.exit_lifecycle_event_id WHERE x.org_id=c.org_id AND x.id=c.exit_case_id OFFSET 0) l \
        WHERE c.org_id=$1 AND c.id=ANY($2) AND l.state='SCHEDULED')) \
      AND i.status IN ('OPEN','BLOCKED') AND i.requested_on IS NULL")
        .bind(org).bind(cases).execute(tx.as_mut()).await?;
    super::applicability::apply(tx, org, cases, register).await?;
    let rows = sqlx::query(concat!("SELECT i.id,c.id AS case_id,i.kind,i.requested_on,i.due_basis,c.kind AS case_kind,c.effective_date,t.legal,t.due_anchor,t.due_rule_kind,COALESCE(i.due_rule_ref,t.due_register_code) AS due_register_code,\
      t.opens_on AS fixed_opens,COALESCE(i.opens_rule_ref,t.opens_rule_ref) AS opens_rule_ref,ct.release_disposition,s.case_opens_offset_days,s.recording_held,\
      (now() AT TIME ZONE lifecycle_time_zone(c.org_id,c.employee_id,c.effective_date,c.workplace_id))::date AS today, \
      lifecycle_go_live_on(c.org_id,c.employee_id,c.effective_date,c.workplace_id) AS go_live_on, \
      COALESCE(s.filing_rule->>'filing_kind'='ACQUIRE' AND EXISTS(SELECT 1 FROM (SELECT l.* FROM employee_lifecycle_events l \
        WHERE l.org_id=c.org_id AND l.id=c.trigger_id OFFSET 0) l JOIN employees x ON x.org_id=l.org_id AND x.id=l.employee_id WHERE",
      crate::hire_day_unrecorded!("l", "x.hire_date", "s.filing_rule->>'insurer'"),
      "),false) AS undated \
      FROM lifecycle_case_items i CROSS JOIN LATERAL (SELECT c.id,c.org_id,c.employee_id,c.workplace_id,c.effective_date, \
        c.trigger_id,c.exit_case_id,c.template_key,c.template_version,c.kind,c.state FROM lifecycle_cases c \
        WHERE c.org_id=i.org_id AND c.id=i.case_id OFFSET 0) c \
      JOIN case_template_items t ON t.template_key=c.template_key AND t.version=c.template_version AND (t.item_key=i.item_key \
        OR (i.source='AD_HOC' AND i.kind='FIL' AND t.kind='FIL' AND t.due_register_code=i.due_rule_ref)) \
      JOIN case_templates ct ON ct.template_key=c.template_key AND ct.version=c.template_version \
      LEFT JOIN lifecycle_filing_rules s ON s.code=t.due_register_code AND s.effective_from<=c.effective_date \
        AND (s.effective_to_exclusive IS NULL OR c.effective_date<s.effective_to_exclusive) \
      WHERE i.org_id=$1 AND i.case_id=ANY($2) AND c.state='OPEN' AND i.status IN ('OPEN','PENDING_TRIGGER','BLOCKED') ORDER BY i.case_id,i.item_key FOR UPDATE OF i"))
        .bind(org).bind(cases).fetch_all(tx.as_mut()).await?;
    let mut holds = Vec::new();
    let mut windows = Vec::with_capacity(rows.len());
    for row in rows {
        if let Some(held) = row.try_get::<Option<bool>, _>("recording_held")? {
            holds.push(serde_json::json!({"id":row.try_get::<Uuid,_>("id")?,"case_id":row.try_get::<Uuid,_>("case_id")?,"held":held}));
        }
        let super::window::Window {
            opens: opening,
            due,
            disposition,
            basis,
        } = if row.try_get("undated")? {
            // Not settled as before go-live either, which a step never comes back from.
            super::window::Window {
                opens: None,
                due: None,
                disposition: "UNKNOWN",
                basis: serde_json::json!({"unknown":true}),
            }
        } else {
            super::window::calculate(&row, register)?
        };
        let mut basis = basis;
        if let Some(applicability) = row
            .try_get::<serde_json::Value, _>("due_basis")?
            .get("applicability")
        {
            basis["applicability"] = applicability.clone();
        }
        windows.push(serde_json::json!({"id":row.try_get::<Uuid,_>("id")?,"opens":opening.map(|d|d.to_string()),
            "opens_ref":row.try_get::<Option<String>,_>("opens_rule_ref")?,"due":due.map(|d|d.to_string()),
            "disposition":disposition,"basis":basis}));
    }
    // A draft obligation never traps its case, and nothing waits on its review: an item an
    // older release held for review opens again. Keep each JSON row a point lookup before the
    // bulk transaction has table statistics.
    sqlx::query("UPDATE lifecycle_case_items i SET blocks_close=s.blocks_close AND NOT r.held, \
      status=CASE WHEN i.status_code='LEGAL_REVIEW' THEN 'OPEN' ELSE i.status END, \
      status_code=CASE WHEN i.status_code='LEGAL_REVIEW' THEN NULL ELSE i.status_code END,version=i.version+1 \
      FROM jsonb_to_recordset($3) r(id uuid,case_id uuid,held boolean) CROSS JOIN LATERAL ( \
        SELECT source.id,t.blocks_close FROM lifecycle_case_items source \
        JOIN lifecycle_cases c ON c.org_id=source.org_id AND c.id=source.case_id \
        JOIN case_template_items t ON t.template_key=c.template_key AND t.version=c.template_version AND t.item_key=source.item_key \
        WHERE source.org_id=$1 AND source.id=r.id AND source.case_id=r.case_id AND source.case_id=ANY($2) OFFSET 0 \
      ) s WHERE i.org_id=$1 AND i.case_id=ANY($2) AND i.id=s.id \
      AND (i.blocks_close,i.status_code) IS DISTINCT FROM (s.blocks_close AND NOT r.held, \
        CASE WHEN i.status_code='LEGAL_REVIEW' THEN NULL ELSE i.status_code END)")
        .bind(org).bind(cases).bind(serde_json::Value::Array(holds)).execute(tx.as_mut()).await?;
    sqlx::query("UPDATE lifecycle_case_items i SET opens_on=r.opens, \
      opens_rule_ref=CASE WHEN r.disposition='PRE_CONSOLE' THEN i.opens_rule_ref ELSE r.opens_ref END,due_date=r.due, \
      due_disposition=CASE WHEN r.disposition='PRE_CONSOLE' THEN 'UNKNOWN' ELSE r.disposition END, \
      due_basis=CASE WHEN r.disposition='PRE_CONSOLE' THEN i.due_basis ELSE r.basis END, \
      status=CASE WHEN r.disposition='PRE_CONSOLE' THEN 'NOT_APPLICABLE' ELSE i.status END, \
      status_code=CASE WHEN r.disposition='PRE_CONSOLE' THEN 'PRE_CONSOLE' ELSE i.status_code END, \
      done_at=CASE WHEN r.disposition='PRE_CONSOLE' THEN now() ELSE i.done_at END,version=i.version+1 \
      FROM jsonb_to_recordset($3) r(id uuid,opens date,opens_ref text,due date,disposition text,basis jsonb) \
      WHERE i.org_id=$1 AND i.case_id=ANY($2) AND i.id=r.id AND (r.disposition='PRE_CONSOLE' \
        OR (i.opens_on,i.opens_rule_ref,i.due_date,i.due_disposition,i.due_basis) IS DISTINCT FROM (r.opens,r.opens_ref,r.due,r.disposition,r.basis))")
        .bind(org).bind(cases).bind(serde_json::Value::Array(windows)).execute(tx.as_mut()).await?;
    sqlx::query("UPDATE lifecycle_case_items i SET status='OPEN',version=i.version+1 FROM lifecycle_cases c \
      WHERE i.org_id=$1 AND c.org_id=i.org_id AND c.id=i.case_id AND c.id=ANY($2) AND i.status='PENDING_TRIGGER' \
      AND i.mode<>'REQUESTED' AND (i.opens_on IS NULL OR i.opens_on<=(now() AT TIME ZONE lifecycle_time_zone(c.org_id,c.employee_id,c.effective_date,c.workplace_id))::date) \
      AND NOT EXISTS(SELECT 1 FROM employee_lifecycle_events l WHERE l.org_id=c.org_id AND l.id=COALESCE((SELECT x.exit_lifecycle_event_id FROM employee_exit_cases x WHERE x.org_id=c.org_id AND x.id=c.exit_case_id),c.trigger_id) AND l.state='SCHEDULED')")
        .bind(org).bind(cases).execute(tx.as_mut()).await?;
    super::open::filings(tx, org, cases, register).await?;
    super::group_transfer::observe_many(tx, org, cases).await?;
    super::hire_facts::observe_many(tx, org, cases).await?;
    observe(tx, org, cases).await
}

async fn observe(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    cases: &[Uuid],
) -> Result<(), HrError> {
    sqlx::query("UPDATE lifecycle_case_items i SET status='DONE_OBSERVED',observed_ref=jsonb_build_object('table','employee_lifecycle_events','id',l.id),\
      done_at=now(),version=i.version+1 FROM lifecycle_cases c CROSS JOIN LATERAL (SELECT l.id,l.state FROM employee_lifecycle_events l \
        WHERE l.org_id=c.org_id AND l.id=COALESCE((SELECT x.exit_lifecycle_event_id FROM employee_exit_cases x \
          WHERE x.org_id=c.org_id AND x.id=c.exit_case_id),c.trigger_id) OFFSET 0) l \
      WHERE i.org_id=$1 AND c.org_id=i.org_id AND c.id=i.case_id AND c.id=ANY($2) AND i.item_key IN ('R1','X1','X2') \
      AND i.mode='OBSERVED' AND i.status IN ('OPEN','PENDING_TRIGGER') AND l.state='APPLIED'")
        .bind(org).bind(cases).execute(tx.as_mut()).await?;
    // The recorded filings come first, each found by its item's own keys, for the same reason.
    sqlx::query("WITH recorded AS MATERIALIZED (SELECT i.id AS item,r.id FROM lifecycle_case_items i \
        CROSS JOIN LATERAL (SELECT f.* FROM filing_obligations f WHERE f.org_id=i.org_id AND f.id=i.filing_obligation_id OFFSET 0) f \
        JOIN LATERAL (SELECT r.* FROM insurance_filing_records r \
          WHERE r.org_id=f.org_id AND COALESCE(r.event_id,r.request_id)=f.event_id AND r.filing_kind=f.filing_kind AND r.insurer=f.insurer \
          ORDER BY r.version DESC LIMIT 1) r ON r.action='COMPLETE' \
        WHERE i.org_id=$1 AND i.case_id=ANY($2) AND i.status IN ('OPEN','PENDING_TRIGGER','BLOCKED')) \
      UPDATE lifecycle_case_items i SET status='DONE_OBSERVED',observed_ref=jsonb_build_object('table','insurance_filing_records','id',r.id),\
      done_at=now(),version=i.version+1 FROM recorded r \
      WHERE i.org_id=$1 AND i.id=r.item AND i.status IN ('OPEN','PENDING_TRIGGER','BLOCKED')")
        .bind(org).bind(cases).execute(tx.as_mut()).await?;
    Ok(())
}
