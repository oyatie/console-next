#[path = "filing_query_answers.rs"]
mod answer;
#[path = "filing_query_page.rs"]
mod page;
#[path = "filing_query_parts.rs"]
mod parts;
pub(crate) use answer::{answers, inbox_id};
use page::{push_employee_join, push_page_order};
pub(crate) use parts::non_employee_types;
pub(super) use parts::non_employee_types_sql;
use parts::{
    ASSESSMENT_FIELDS, CASE_ID, EI_ACTION, ENDED_ON, FILING, FILING_FACTS, REQUESTED_ON,
    RULE_JOINS, WORKPLACE_NAME, push_placement,
};

use super::FilingQuery;
use super::filing_hire::{
    ACQUIRED_ON, ACQUISITION_FILED, CORRECTED_HIRE, REPORTED_EXITS, SOURCES, WHERE,
};
use crate::HrError;
use crate::authz::{HrReach, Tier, hr_reach_in, push_reach};
use console_compliance_domain::statutory::StatutoryRegister;
use console_platform_authz::{Feature, Principal};
use sqlx::{Postgres, QueryBuilder, Transaction, postgres::PgRow};
use uuid::Uuid;

pub(super) async fn rows(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    query: &FilingQuery,
    register: &StatutoryRegister,
) -> Result<Vec<PgRow>, HrError> {
    query_rows(tx, principal, query, register, false, None, None).await
}

pub(super) async fn query_rows(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    query: &FilingQuery,
    register: &StatutoryRegister,
    lightweight: bool,
    selected: Option<Vec<String>>,
    bounds: Option<serde_json::Value>,
) -> Result<Vec<PgRow>, HrError> {
    let reader = Reader {
        org: *principal.org_id.as_uuid(),
        reach: hr_reach_in(principal, Feature::EmployeeDirectoryManage, Tier::Branch)?,
        reported_exits: false,
    };
    rows_for(tx, &reader, query, register, lightweight, selected, bounds).await
}

struct Reader {
    org: Uuid,
    reach: HrReach,
    reported_exits: bool,
}

async fn rows_for(
    tx: &mut Transaction<'_, Postgres>,
    reader: &Reader,
    query: &FilingQuery,
    register: &StatutoryRegister,
    lightweight: bool,
    selected: Option<Vec<String>>,
    bounds: Option<serde_json::Value>,
) -> Result<Vec<PgRow>, HrError> {
    let bounds = match bounds {
        Some(bounds) => bounds,
        None => super::filing_boundary::load(tx, reader.org, reader.reported_exits).await?,
    };
    let reach = &reader.reach;
    let placement_filter = query.workplace_id.is_some()
        || query.legal_entity_id.is_some()
        || matches!(reach, HrReach::Within { scope, .. } if !scope.is_empty());
    // A constant lower bound across tenant zones avoids recalculating placement
    // for every excluded candidate. The exact check still uses the owning zone.
    let mut q = QueryBuilder::<Postgres>::new(
        "WITH boundary AS MATERIALIZED (SELECT tenant.id AS org_id,COALESCE(phase.go_live_at,now()) AS go_live_at,min((COALESCE(phase.go_live_at,now()) AT TIME ZONE zones.time_zone)::date) AS go_live_on, \
         CASE WHEN count(zones.time_zone)=1 THEN (SELECT time_zone FROM lifecycle_country_packs WHERE is_default) END AS shared_time_zone \
         FROM (SELECT ",
    );
    q.push_bind(reader.org).push(
        "::uuid AS id) tenant LEFT JOIN tenant_phase phase ON phase.org_id=tenant.id \
         CROSS JOIN LATERAL (SELECT time_zone FROM lifecycle_country_packs WHERE is_default \
           UNION SELECT time_zone FROM workplaces WHERE org_id=tenant.id \
           UNION SELECT time_zone FROM legal_entities WHERE org_id=tenant.id) zones GROUP BY tenant.id,phase.go_live_at), \
         age_facts AS MATERIALIZED (SELECT DISTINCT ON (COALESCE(event_id,request_id),insurer,filing_kind) COALESCE(event_id,request_id) AS source_id,insurer,filing_kind,applicability_facts \
           FROM insurance_filing_records WHERE org_id=(SELECT org_id FROM boundary) AND filing_kind='AGE60' AND applicability_facts IS NOT NULL \
           ORDER BY COALESCE(event_id,request_id),insurer,filing_kind,version DESC), \
         presence AS MATERIALIZED (SELECT \
           EXISTS(SELECT 1 FROM insurance_filing_records WHERE org_id=(SELECT org_id FROM boundary)) AS receipts, \
           EXISTS(SELECT 1 FROM insurance_filing_requests WHERE org_id=(SELECT org_id FROM boundary)) AS requests, \
           EXISTS(SELECT 1 FROM employee_lifecycle_events WHERE org_id=(SELECT org_id FROM boundary) AND event_type IN ('TERMINATE','OFFBOARD','GROUP_TRANSFER') AND state IN ('APPLIED','SCHEDULED')) AS exits), ",
    ).push(SOURCES);
    if reader.reported_exits {
        q.push(REPORTED_EXITS);
    }
    q.push("), rules AS MATERIALIZED (SELECT DISTINCT * FROM jsonb_to_recordset(");
    q.push_bind(bounds).push(
        ") AS r(event_from date,event_until date,recording_held boolean,requires_workplace_change boolean,\
         trigger_event_kinds text[],filing_kind text,insurer text,is_age boolean,earliest_event_on date)",
    );
    if query.kind.as_deref() == Some("AGE60") {
        q.push(" WHERE r.filing_kind = 'AGE60'");
    } else if query.inbox_scan_limit.is_some() || lightweight {
        // Birthday tasks use a companion read. Remove those historical versions
        // once, before the lateral rule scan runs for each employee event.
        q.push(" WHERE r.filing_kind <> 'AGE60'");
    }
    q.push(
        "), \
      filtered AS (SELECT l.id,l.org_id,l.created_at AS source_created_at, \
      'insurance_filing_' || kind.k || '_' || agency.insurer || ':' || l.id AS inbox_id,l.employee_id, \
      kind.k AS kind,agency.insurer AS insurer,rule.recording_held, \
      rule.event_on::text AS effective_date, \
      l.effective_date::date AS source_on,l.placement_date,l.source_type,l.source_event_id,l.event_type, \
      x.name,x.employee_number,x.birth_date::text,profile.employment_type, \
      CASE WHEN kind.k='AGE60' THEN COALESCE(x.birth_date::text,assessment.applicability_facts->>'birth_date') END AS assessment_birth_date",
    );
    if placement_filter {
        q.push(",ea.legal_entity_id,ea.workplace_id");
    }
    push_employee_join(&mut q);
    q.push(RULE_JOINS);
    if placement_filter {
        push_placement(&mut q, false);
    }
    if query.filing_id.is_some() {
        q.push(FILING);
    }
    q.push(WHERE)
        .push(" AND (profile.employment_type IS NULL OR profile.employment_type <> ALL(")
        .push(non_employee_types_sql())
        // Whoever was reported while employed keeps those records, and the loss of that insurance is still to report.
        .push(
            ") OR EXISTS (SELECT 1 FROM insurance_filing_records r WHERE r.org_id=l.org_id AND (r.event_id=l.id OR r.request_id=l.id) \
              AND r.filing_kind=kind.k AND r.insurer=agency.insurer) OR (kind.k<>'ACQUIRE' AND (SELECT ",
        )
        .push(ACQUISITION_FILED)
        .push(" FROM (SELECT l.org_id,l.employee_id,l.placement_date,l.source_type,'LOSE' AS kind,agency.insurer) l)))")
        .push(" AND ");
    q.push(" (kind.k='AGE60' OR ");
    push_reach(&mut q, reach);
    q.push(")");
    // These candidates are absent under the shared assessment, including its stored-facts fallback.
    q.push(" AND (kind.k <> 'AGE60' OR (agency.insurer = 'NPS' \
      AND COALESCE(x.birth_date::text, assessment.applicability_facts->>'birth_date') IS NOT NULL))");
    if let Some(id) = query.filing_id {
        q.push(" AND f.id = ").push_bind(id);
    }
    if let Some(as_of) = query.inbox_as_of {
        q.push(" AND l.created_at <= ").push_bind(as_of);
    }
    if let Some(ids) = &selected {
        // Restrict native event keys before the per-person lateral; the full task key is checked below.
        // A bound array is a plain filter the planner pushes into each `sources` branch, so only the
        // selected events resolve their filing date; a join to the unnested keys resolved them all.
        let events: Vec<uuid::Uuid> = ids
            .iter()
            .filter_map(|id| id.split(':').nth(1)?.parse().ok())
            .collect();
        q.push(" AND l.id = ANY(").push_bind(events).push(")");
    }
    for (column, value) in [
        ("ea.workplace_id", query.workplace_id),
        ("ea.legal_entity_id", query.legal_entity_id),
        ("l.id", query.event_id),
    ] {
        if let Some(id) = value {
            if column == "l.id" {
                q.push(" AND l.id = ").push_bind(id);
            } else {
                q.push(" AND (kind.k='AGE60' OR ")
                    .push(column)
                    .push(" = ")
                    .push_bind(id)
                    .push(")");
            }
        }
    }
    if let Some(search) = query.search.as_ref().filter(|s| !s.trim().is_empty()) {
        q.push(" AND (e.name ILIKE ")
            .push_bind(format!("%{}%", search.trim()))
            .push(" OR e.employee_number ILIKE ")
            .push_bind(format!("%{}%", search.trim()))
            .push(")");
    }
    for (column, value) in [
        ("agency.insurer", query.insurer.as_ref()),
        ("kind.k", query.kind.as_ref()),
    ] {
        if let Some(value) = value {
            q.push(" AND ").push(column).push(" = ").push_bind(value);
        }
    }
    let needs_age = query.kind.as_deref() == Some("AGE60")
        || (!lightweight
            && selected.as_ref().is_none_or(|ids| {
                ids.iter()
                    .any(|id| id.starts_with("insurance_filing_AGE60_"))
            }));
    let candidate_query = FilingQuery {
        inbox_scan_limit: if needs_age {
            query.inbox_scan_limit
        } else {
            Some(0)
        },
        ..query.clone()
    };
    super::filing_age::candidates(&mut q, &candidate_query, register)?;
    q.push(if lightweight {
        "), paged AS (SELECT * FROM candidates"
    } else {
        "), paged AS MATERIALIZED (SELECT * FROM candidates"
    });
    let order = if lightweight {
        ""
    } else if let Some(selected) = selected {
        q.push(" WHERE inbox_id = ANY(")
            .push_bind(selected)
            .push(")");
        ""
    } else {
        push_page_order(&mut q, query)
    };
    // Resolve each selected workplace once; unplaced legacy rows keep the employee fallback.
    q.push("), hydrated AS MATERIALIZED (SELECT ");
    if lightweight {
        // Keep only assessment, cursor and timezone inputs while grouping the
        // whole cohort. The selected page below still projects every task field.
        q.push(
            "l.kind,l.insurer,l.effective_date,l.source_event_id,l.birth_date,l.employment_type,\
            l.inbox_id,l.created_at,l.recording_held,l.employee_id,",
        );
    } else {
        q.push("l.*,");
    }
    if !placement_filter || lightweight {
        q.push("ea.legal_entity_id,ea.workplace_id,");
    }
    q.push("l.placement_date::date AS placement_on,personal.nationality, ")
        .push(FILING_FACTS)
        .push(" AS applicability_facts,receipt.action,")
        .push(EI_ACTION)
        .push(" AS ei_action,")
        .push(ACQUISITION_FILED)
        .push(" AS acquisition_filed,")
        .push(REQUESTED_ON)
        .push(" AS requested_acquisition_on,");
    if lightweight {
        // Acquisition owns its anchor; ended_on only affects birthday assessments.
        q.push("CASE WHEN l.kind='ACQUIRE' THEN NULL::text ELSE ")
            .push(ACQUIRED_ON)
            .push(" END AS acquired_on,");
        q.push(if query.kind.as_deref() == Some("AGE60") {
            ENDED_ON
        } else {
            "NULL::text"
        })
        .push(" AS ended_on");
    } else {
        // Only a task's detail names the corrected hire date; the cohort rank never reads it.
        q.push(CORRECTED_HIRE);
        q.push(ACQUIRED_ON).push(" AS acquired_on,").push(ENDED_ON).push(" AS ended_on,")
            .push("f.id AS filing_obligation_id,").push(CASE_ID).push(" AS lifecycle_case_id,")
            .push(WORKPLACE_NAME).push(" AS workplace_name,")
            .push("COALESCE(receipt.version,0) AS version,CASE WHEN receipt.action='COMPLETE' THEN receipt.completed_on::text END AS completed_on, \
      receipt.receipt_number,receipt.loss_code,receipt.detail,receipt.not_applicable_reason,receipt.total_remuneration_won");
    }
    q.push(" FROM paged l CROSS JOIN LATERAL (SELECT l.kind AS k) kind CROSS JOIN LATERAL (SELECT l.insurer) agency");
    if placement_filter {
        q.push(" CROSS JOIN LATERAL (SELECT l.legal_entity_id,l.workplace_id) ea ");
    } else {
        // Ranking needs the assignment only to distinguish local calendars in multi-zone tenants.
        push_placement(&mut q, lightweight);
    }
    if !lightweight {
        q.push(FILING);
    }
    q.push(
        " LEFT JOIN employee_personal_facts personal ON personal.org_id=l.org_id AND personal.employee_id=l.employee_id LEFT JOIN LATERAL (SELECT r.* FROM insurance_filing_records r WHERE (SELECT receipts FROM presence) AND r.org_id=l.org_id AND (r.event_id=l.id OR r.request_id=l.id) AND r.insurer=l.insurer AND r.filing_kind=l.kind ORDER BY r.version DESC LIMIT 1) receipt ON true \
      )",
    );
    page::push_workplace_zones(&mut q, lightweight);
    q.push("SELECT ");
    if lightweight {
        q.push(ASSESSMENT_FIELDS)
            .push(", array_agg(inbox_id) AS inbox_ids, array_agg(created_at) AS inbox_created, ");
    } else {
        q.push("zoned.*, ");
    }
    q.push("(COALESCE(").push_bind(query.inbox_as_of)
        .push(",now()) AT TIME ZONE time_zone)::date AS today, ((SELECT go_live_at FROM boundary) AT TIME ZONE time_zone)::date AS go_live_on FROM zoned");
    if lightweight {
        q.push(" GROUP BY ")
            .push(ASSESSMENT_FIELDS)
            .push(", today, go_live_on");
    } else {
        q.push(order);
    }
    Ok(q.build().fetch_all(tx.as_mut()).await?)
}

#[cfg(test)]
#[path = "filing_query_tests.rs"]
mod tests;
