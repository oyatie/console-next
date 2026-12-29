// SPDX-License-Identifier: LicenseRef-Proprietary
//! Openers run on the event writer's connection; a rollback removes the dossier too.
use crate::HrError;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

pub(crate) async fn event(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    event: Uuid,
) -> Result<(), HrError> {
    event_with_register(tx, org, event, None).await
}
pub(crate) async fn event_with_register(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    event: Uuid,
    register: Option<&console_compliance_domain::statutory::StatutoryRegister>,
) -> Result<(), HrError> {
    events_with_register(tx, org, std::slice::from_ref(&event), register).await
}

pub(crate) async fn events_with_register(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    events: &[Uuid],
    register: Option<&console_compliance_domain::statutory::StatutoryRegister>,
) -> Result<(), HrError> {
    let cases: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO lifecycle_cases (org_id,id,kind,variant,subject_kind,employee_id,employment_id,branch_id,org_unit_id,\
         legal_entity_id,workplace_id,trigger_kind,trigger_id,effective_date,template_key,template_version,opened_by) \
         SELECT l.org_id,COALESCE(x.id,gen_random_uuid()),m.case_kind,CASE WHEN m.case_kind='APPOINT' AND l.to_workplace_id IS NOT NULL AND (SELECT previous.workplace_id FROM employment_assignments previous WHERE previous.org_id=l.org_id AND previous.employee_id=l.employee_id AND previous.superseded_at IS NULL AND previous.valid_from<l.effective_date::date ORDER BY previous.valid_from DESC LIMIT 1) IS DISTINCT FROM l.to_workplace_id THEN 'WORKPLACE_CHANGE' END,'EMPLOYMENT',l.employee_id,b.employment_id,COALESCE((SELECT w.default_branch_id FROM workplaces w WHERE w.org_id=l.org_id AND w.id=COALESCE(l.to_workplace_id,a.workplace_id)),e.home_branch_id),CASE WHEN l.event_type='GROUP_TRANSFER' THEN COALESCE(l.to_org_unit_id,e.org_unit_id) ELSE COALESCE(l.to_org_unit_id,l.from_org_unit_id,e.org_unit_id) END,\
         a.legal_entity_id,COALESCE(l.to_workplace_id,a.workplace_id),\
         CASE WHEN x.id IS NULL THEN 'LIFECYCLE_EVENT' ELSE 'EXIT_CASE' END,\
         COALESCE(x.id,l.id),l.effective_date::date,t.template_key,t.version,l.created_by \
         FROM employee_lifecycle_events l JOIN lifecycle_case_triggers m ON m.event_type=l.event_type \
         JOIN person_employees_current e ON e.org_id=l.org_id AND e.id=l.employee_id \
         LEFT JOIN employment_source_bindings b ON b.org_id=l.org_id AND b.employee_id=l.employee_id \
         LEFT JOIN LATERAL (SELECT * FROM employment_assignments a WHERE a.org_id=l.org_id AND a.employee_id=l.employee_id \
           AND a.superseded_at IS NULL AND a.valid_from<=l.effective_date::date ORDER BY a.valid_from DESC LIMIT 1) a ON true \
         LEFT JOIN employee_exit_cases x ON x.org_id=l.org_id AND x.employee_id=l.employee_id AND m.case_kind='EXIT' \
           AND (x.exit_lifecycle_event_id=l.id OR (l.event_type='TERMINATE' AND x.id::text=current_setting('app.confirming_exit_case',true))) \
         JOIN LATERAL (SELECT * FROM case_templates t WHERE t.template_key=m.template_key AND t.effective_from<=l.effective_date::date \
           AND (t.effective_to_exclusive IS NULL OR l.effective_date::date<t.effective_to_exclusive) ORDER BY t.effective_from DESC LIMIT 1) t ON true \
         WHERE l.org_id=$1 AND l.id=ANY($2) AND l.state IN ('APPLIED','SCHEDULED') \
           AND NOT (l.event_type='REHIRE' AND l.to_status='PRE_HIRE') \
         ON CONFLICT DO NOTHING RETURNING id",
    ).bind(org).bind(events).fetch_all(tx.as_mut()).await?;
    items_many(tx, org, &cases).await?;
    if let Some(register) = register {
        // Operational UNKNOWN rows need no legal calculation; event receipts were inserted above.
        let dated: Vec<Uuid> = sqlx::query_scalar("SELECT c.id FROM lifecycle_cases c WHERE c.org_id=$1 AND c.id=ANY($2) \
          AND EXISTS(SELECT 1 FROM case_template_items t WHERE t.template_key=c.template_key AND t.version=c.template_version \
            AND (t.variants IS NULL OR c.variant=ANY(t.variants)) AND (t.legal OR t.due_rule_kind<>'UNKNOWN' OR t.opens_on IS NOT NULL OR t.opens_rule_ref IS NOT NULL OR cardinality(t.applicability)>0))")
            .bind(org).bind(&cases).fetch_all(tx.as_mut()).await?;
        super::dates::refresh_many(tx, org, &dated, register).await?;
    } else {
        initialise_many(tx, org, &cases).await?;
    }
    // Applying a scheduled event releases only its event gate; legal windows remain separate.
    // An event's own cases are LIFECYCLE_EVENT ones (an exit case's case is keyed by the exit
    // case); naming the kind reaches them through the event-once index, where a bare trigger
    // match read every case of the tenant on each call, and a change set calls once per line.
    // The cases come first, by key: joined, each item of a transaction that has just opened
    // thousands of cases read every one of them.
    sqlx::query("UPDATE lifecycle_case_items i SET status='OPEN',version=i.version+1 \
      WHERE i.org_id=$1 AND i.case_id=ANY(ARRAY(SELECT c.id FROM lifecycle_cases c \
        JOIN employee_lifecycle_events l ON l.org_id=c.org_id AND l.id=c.trigger_id \
        WHERE c.org_id=$1 AND c.trigger_kind='LIFECYCLE_EVENT' AND c.trigger_id=ANY($2) AND l.state='APPLIED')) \
      AND i.status='PENDING_TRIGGER' AND i.mode<>'REQUESTED' \
      AND (i.opens_on IS NULL OR i.opens_on<=(SELECT l.effective_date::date FROM lifecycle_cases c \
        JOIN employee_lifecycle_events l ON l.org_id=c.org_id AND l.id=c.trigger_id WHERE c.org_id=i.org_id AND c.id=i.case_id))")
        .bind(org).bind(events).execute(tx.as_mut()).await?;
    Ok(())
}

pub(crate) async fn exit(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    exit: Uuid,
) -> Result<(), HrError> {
    exit_many(tx, org, std::slice::from_ref(&exit)).await
}

pub(crate) async fn exit_many(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    exits: &[Uuid],
) -> Result<(), HrError> {
    if exits.is_empty() {
        return Ok(());
    }
    sqlx::query("INSERT INTO lifecycle_cases (org_id,id,kind,variant,subject_kind,employee_id,employment_id,branch_id,org_unit_id,legal_entity_id,workplace_id,\
      trigger_kind,trigger_id,effective_date,template_key,template_version,opened_by) \
      SELECT x.org_id,x.id,'EXIT',lifecycle_exit_variant(x.exit_reason_code),'EMPLOYMENT',x.employee_id,x.employment_id,x.branch_id,e.org_unit_id,a.legal_entity_id,a.workplace_id,\
      'EXIT_CASE',x.id,x.effective_exit_date,t.template_key,t.version,x.reported_by FROM employee_exit_cases x \
      JOIN person_employees_current e ON e.org_id=x.org_id AND e.id=x.employee_id \
      LEFT JOIN LATERAL (SELECT a.legal_entity_id,a.workplace_id FROM employment_assignments a WHERE a.org_id=x.org_id AND a.employee_id=x.employee_id \
        AND a.superseded_at IS NULL AND a.valid_from<=x.effective_exit_date ORDER BY a.valid_from DESC LIMIT 1) a ON true \
      JOIN LATERAL (SELECT * FROM case_templates WHERE kind='EXIT' AND effective_from<=x.effective_exit_date \
        AND (effective_to_exclusive IS NULL OR x.effective_exit_date<effective_to_exclusive) ORDER BY effective_from DESC LIMIT 1) t ON true \
      WHERE x.org_id=$1 AND x.id=ANY($2) ON CONFLICT DO NOTHING")
        .bind(org).bind(exits).execute(tx.as_mut()).await?;
    items_many(tx, org, exits).await?;
    initialise_many(tx, org, exits).await
}

pub(crate) async fn items(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    case: Uuid,
) -> Result<(), HrError> {
    items_many(tx, org, std::slice::from_ref(&case)).await
}
async fn items_many(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    cases: &[Uuid],
) -> Result<(), HrError> {
    sqlx::query("INSERT INTO lifecycle_case_items (org_id,case_id,item_key,source,template_item_version,kind,venue,mode,owner_line,\
      due_rule_ref,opens_rule_ref,due_disposition,status,blocks_close,legal,observed_ref,done_at) \
      SELECT c.org_id,c.id,t.item_key,'TEMPLATE',t.version,t.kind,t.venue,t.mode,t.owner_line,\
      t.due_register_code,t.opens_rule_ref,CASE WHEN t.due_rule_kind='UNKNOWN' THEN 'UNKNOWN' ELSE 'HOLD' END,\
      CASE WHEN t.mode='OBSERVED' AND t.item_key='R1' AND l.state='APPLIED' THEN 'DONE_OBSERVED' \
        WHEN t.mode='REQUESTED' OR l.state='SCHEDULED' THEN 'PENDING_TRIGGER' ELSE 'OPEN' END,t.blocks_close,t.legal, \
      CASE WHEN t.mode='OBSERVED' AND t.item_key='R1' AND l.state='APPLIED' THEN jsonb_build_object('table','employee_lifecycle_events','id',l.id) END, \
      CASE WHEN t.mode='OBSERVED' AND t.item_key='R1' AND l.state='APPLIED' THEN now() END \
      FROM lifecycle_cases c JOIN case_template_items t ON t.template_key=c.template_key AND t.version=c.template_version \
      LEFT JOIN LATERAL (SELECT l.id,l.state FROM employee_lifecycle_events l WHERE l.org_id=c.org_id \
      AND l.id=c.trigger_id OFFSET 0) l ON true \
      WHERE c.org_id=$1 AND c.id=ANY($2) AND (t.variants IS NULL OR c.variant=ANY(t.variants)) \
      ON CONFLICT DO NOTHING")
        .bind(org).bind(cases).execute(tx.as_mut()).await?;
    Ok(())
}

pub(crate) async fn cancel(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    event: Uuid,
    reason: &str,
) -> Result<(), HrError> {
    // The cases `event` opened, found by index rather than by reading the tenant's cases: a lifecycle event's own
    // (lifecycle_cases_event_once), an exit case's own (its trigger is its id), and the exit case recording the event
    // (an exit case's lifecycle case shares its id). Code opens cases only from those two trigger kinds.
    let found: Vec<Uuid> = sqlx::query_scalar(
        "SELECT t.id FROM lifecycle_cases t WHERE t.org_id=$1 AND t.trigger_kind='LIFECYCLE_EVENT' AND t.trigger_id=$2 \
         UNION SELECT t.id FROM lifecycle_cases t WHERE t.org_id=$1 AND t.trigger_kind='EXIT_CASE' AND t.id=$2 \
         UNION SELECT e.id FROM employee_exit_cases x JOIN lifecycle_cases e ON e.org_id=x.org_id AND e.id=x.id AND e.exit_case_id=x.id \
           WHERE x.org_id=$1 AND x.exit_lifecycle_event_id=$2",
    )
    .bind(org)
    .bind(event)
    .fetch_all(tx.as_mut())
    .await?;
    if found.is_empty() {
        return Ok(());
    }
    // Locked by primary key in id order, as before.
    let cases: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM lifecycle_cases WHERE org_id=$1 AND id=ANY($2) ORDER BY id FOR UPDATE",
    )
    .bind(org)
    .bind(&found)
    .fetch_all(tx.as_mut())
    .await?;
    sqlx::query("UPDATE lifecycle_case_items i SET status='CANCELLED',status_code='EVENT_WITHDRAWN',done_at=now(),version=i.version+1 \
      WHERE i.org_id=$1 AND i.case_id=ANY($2) AND i.status IN ('PENDING_TRIGGER','OPEN','BLOCKED')")
        .bind(org).bind(&cases).execute(tx.as_mut()).await?;
    sqlx::query("UPDATE lifecycle_cases c SET state='CANCELLED',closed_at=now(),close_basis=NULL,cancellation_reason=COALESCE((SELECT l.cancel_reason FROM employee_lifecycle_events l WHERE l.org_id=c.org_id AND l.id=$2),$3),version=c.version+1 \
      WHERE c.org_id=$1 AND c.id=ANY($4) AND c.state IN ('OPEN','CANCELLED')")
        .bind(org).bind(event).bind(reason).bind(&cases).execute(tx.as_mut()).await?;
    Ok(())
}

pub(crate) async fn filings(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    cases: &[Uuid],
    register: &console_compliance_domain::statutory::StatutoryRegister,
) -> Result<(), HrError> {
    let rows = sqlx::query("SELECT i.id,i.due_rule_ref,c.effective_date,c.trigger_id,c.exit_case_id,x.exit_lifecycle_event_id \
      FROM lifecycle_case_items i CROSS JOIN LATERAL (SELECT c.org_id,c.effective_date,c.trigger_id,c.exit_case_id \
        FROM lifecycle_cases c WHERE c.org_id=i.org_id AND c.id=i.case_id OFFSET 0) c \
      LEFT JOIN employee_exit_cases x ON x.org_id=c.org_id AND x.id=c.exit_case_id \
      WHERE i.org_id=$1 AND i.case_id=ANY($2) AND i.kind='FIL' AND i.filing_obligation_id IS NULL AND i.status IN ('OPEN','PENDING_TRIGGER','BLOCKED')")
        .bind(org).bind(cases).fetch_all(tx.as_mut()).await?;
    let mut links = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(code) = row.try_get::<Option<String>, _>("due_rule_ref")? else {
            continue;
        };
        let Some(rule) = register.filing_rule_by_code(&code, row.try_get("effective_date")?)?
        else {
            continue;
        };
        let event = row
            .try_get::<Option<Uuid>, _>("exit_lifecycle_event_id")?
            .or_else(|| {
                if row.get::<Option<Uuid>, _>("exit_case_id").is_none() {
                    row.get("trigger_id")
                } else {
                    None
                }
            });
        let Some(event) = event else { continue };
        links.push(
            serde_json::json!({"item":row.try_get::<Uuid,_>("id")?,"event":event,
            "kind":rule.filing_kind,"insurer":rule.insurer}),
        );
    }
    if links.is_empty() {
        return Ok(());
    }
    let links = serde_json::Value::Array(links);
    sqlx::query("INSERT INTO filing_obligations (org_id,event_id,filing_kind,insurer) \
      SELECT DISTINCT $1,r.event,r.kind,r.insurer FROM jsonb_to_recordset($2) r(event uuid,kind text,insurer text) ON CONFLICT DO NOTHING")
        .bind(org).bind(&links).execute(tx.as_mut()).await?;
    sqlx::query("UPDATE lifecycle_case_items SET filing_obligation_id=f.id \
      FROM jsonb_to_recordset($2) r(item uuid,event uuid,kind text,insurer text),filing_obligations f \
      WHERE lifecycle_case_items.org_id=$1 AND lifecycle_case_items.id=r.item AND f.org_id=$1 \
      AND f.event_id=r.event AND f.filing_kind=r.kind AND f.insurer=r.insurer")
        .bind(org).bind(links).execute(tx.as_mut()).await?;
    Ok(())
}

pub(crate) async fn initialise(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    case: Uuid,
) -> Result<(), HrError> {
    initialise_many(tx, org, std::slice::from_ref(&case)).await
}

async fn initialise_many(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    cases: &[Uuid],
) -> Result<(), HrError> {
    if cases.is_empty() {
        return Ok(());
    }
    let rows: Vec<(Option<String>, time::Date, time::Date)> = sqlx::query_as("SELECT DISTINCT COALESCE(i.due_rule_ref,t.due_register_code),c.effective_date, \
      (now() AT TIME ZONE lifecycle_time_zone(c.org_id,c.employee_id,c.effective_date,c.workplace_id))::date \
      FROM lifecycle_cases c LEFT JOIN LATERAL (SELECT i.item_key,i.due_rule_ref FROM lifecycle_case_items i \
        WHERE i.org_id=c.org_id AND i.case_id=c.id OFFSET 0) i ON true \
      LEFT JOIN case_template_items t ON t.template_key=c.template_key AND t.version=c.template_version AND t.item_key=i.item_key \
      WHERE c.org_id=$1 AND c.id=ANY($2)")
        .bind(org).bind(cases).fetch_all(tx.as_mut()).await?;
    let codes: Vec<_> = rows
        .iter()
        .filter_map(|(code, _, _)| code.as_deref())
        .map(|code| console_compliance_domain::statutory::codes::resolve(code).to_owned())
        .collect();
    let dates: Vec<_> = rows
        .iter()
        .flat_map(|(_, on, today)| [*on, *today])
        .collect();
    let register = console_platform_db::statutory_read::load_statutory_register_for_codes(
        tx.as_mut(),
        &codes,
        &dates,
    )
    .await
    .map_err(|e| HrError::internal(e.to_string()))?;
    super::dates::refresh_many(tx, org, cases, &register).await
}

pub(crate) async fn place(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    on: Option<&str>,
    branch: Option<Uuid>,
) -> Result<(), HrError> {
    sqlx::query("UPDATE lifecycle_cases SET branch_id=COALESCE($4,branch_id) WHERE org_id=$1 AND employee_id=$2 \
      AND kind='HIRE' AND effective_date=$3::date AND state='OPEN'")
        .bind(org).bind(employee).bind(on).bind(branch).execute(tx.as_mut()).await?;
    sqlx::query("UPDATE lifecycle_cases c SET legal_entity_id=a.legal_entity_id,workplace_id=a.workplace_id,employment_id=b.employment_id, \
      branch_id=COALESCE($4,w.default_branch_id,c.branch_id) \
      FROM employment_source_bindings b,employment_assignments a LEFT JOIN workplaces w ON w.org_id=a.org_id AND w.id=a.workplace_id \
      WHERE c.org_id=$1 AND c.employee_id=$2 AND c.kind='HIRE' AND c.effective_date=$3::date \
      AND b.org_id=c.org_id AND b.employee_id=c.employee_id AND a.org_id=c.org_id AND a.employee_id=c.employee_id \
      AND a.superseded_at IS NULL AND a.valid_from<=c.effective_date AND (a.valid_to IS NULL OR c.effective_date<a.valid_to) \
      AND c.state='OPEN'")
      .bind(org).bind(employee).bind(on).bind(branch).execute(tx.as_mut()).await?;
    Ok(())
}
