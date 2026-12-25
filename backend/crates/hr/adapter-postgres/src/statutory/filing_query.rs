#[path = "filing_query_page.rs"]
mod page;
use page::{push_employee_join, push_page_order};

use super::FilingQuery;
use super::filing_hire::{
    ACQUIRED_ON, ACQUISITION_FILED, CORRECTED_HIRE, REPORTED_EXITS, SOURCES, WHERE,
};
use crate::HrError;
use crate::authz::{HrReach, Tier, hr_reach_in, push_reach};
use console_compliance_domain::statutory::{StatutoryRegister, filing::Applicability};
use console_hr_domain::profile::enums::{EmploymentType, WorkerClassification};
use console_platform_authz::{Feature, Principal};
use sqlx::{Postgres, QueryBuilder, Row, Transaction, postgres::PgRow};
use std::collections::HashMap;
use uuid::Uuid;

// ponytail: current `profile.employment_type` is used; dated classification
// (a dispatched→REGULAR employment type change via EMPLOYMENT_TYPE_CHANGE) is
// a known ceiling → WPO-WORKER-FACETS / WPO-ENGAGEMENTS.
pub(crate) fn non_employee_types() -> Vec<&'static str> {
    EmploymentType::ALL
        .iter()
        .copied()
        .filter(|t| {
            matches!(
                t.worker_classification(),
                WorkerClassification::DispatchedIn
                    | WorkerClassification::OutsourcedOnSite
                    | WorkerClassification::PlatformOrFreelance
            )
        })
        .map(EmploymentType::as_str)
        .collect()
}
/// The fixed list as a literal: a bound array hides it from a pooled connection's generic plan,
/// which then estimates that almost no profile passes and re-reads every lifecycle event per person.
pub(super) fn non_employee_types_sql() -> String {
    format!("'{{{}}}'::text[]", non_employee_types().join(","))
}
const RULE_JOINS: &str = " LEFT JOIN LATERAL (SELECT a.workplace_id FROM employment_assignments a WHERE a.org_id=l.org_id AND a.employee_id=l.employee_id \
   AND a.superseded_at IS NULL AND a.valid_from<l.effective_date::date AND l.to_workplace_id IS NOT NULL ORDER BY a.valid_from DESC LIMIT 1) previous ON true \
 CROSS JOIN LATERAL (SELECT DISTINCT r.filing_kind AS k,r.insurer,r.recording_held, \
   r.earliest_event_on,anchor.event_on FROM rules r \
   CROSS JOIN LATERAL (SELECT l.effective_date::date-(l.event_type='GROUP_TRANSFER' AND r.filing_kind='LOSE')::int AS event_on) anchor \
   WHERE ((r.event_from<=anchor.event_on \
     AND (r.event_until IS NULL OR anchor.event_on<r.event_until)) OR r.is_age) \
     AND (NOT r.requires_workplace_change OR (previous.workplace_id IS DISTINCT FROM l.to_workplace_id AND l.to_workplace_id IS NOT NULL)) \
     AND (l.event_type=ANY(r.trigger_event_kinds) OR (l.event_type='STATUTORY_REQUEST' AND r.filing_kind=l.request_kind))) rule \
 CROSS JOIN LATERAL (SELECT rule.k) kind CROSS JOIN LATERAL (SELECT rule.insurer) agency \
 CROSS JOIN LATERAL (SELECT x.id, x.org_id, x.name, x.employee_number, x.home_branch_id, \
   CASE WHEN kind.k IN ('LOSE','SEPARATION_CERTIFICATE') THEN COALESCE(l.from_org_unit_id, x.org_unit_id) \
        ELSE COALESCE(l.to_org_unit_id, x.org_unit_id) END AS org_unit_id) e \
 LEFT JOIN employee_employment_profiles profile ON profile.org_id=x.org_id AND profile.employee_id=x.id \
 LEFT JOIN age_facts assessment ON assessment.source_id=l.id AND assessment.insurer=agency.insurer AND assessment.filing_kind=kind.k \
";
fn push_placement(q: &mut QueryBuilder<Postgres>, only_for_time_zone: bool) {
    q.push(" LEFT JOIN LATERAL (SELECT a.legal_entity_id, a.workplace_id FROM employment_assignments a \
   WHERE a.org_id = l.org_id AND a.employee_id = l.employee_id AND a.superseded_at IS NULL \
     AND a.valid_from <= l.placement_date::date \
     AND (l.source_type <> 'GROUP_TRANSFER' OR kind.k NOT IN ('LOSE','SEPARATION_CERTIFICATE') OR a.valid_from < l.placement_date::date) \
   ");
    if only_for_time_zone {
        q.push(" AND (SELECT shared_time_zone IS NULL FROM boundary)");
    }
    q.push(" ORDER BY a.valid_from DESC LIMIT 1) ea ON TRUE ");
}
const FILING: &str = " LEFT JOIN filing_obligations f ON f.org_id=l.org_id AND f.event_id=l.id AND f.filing_kind=kind.k AND f.insurer=agency.insurer \
";

// Group identical legal inputs before decoding; retain each task's own server identity.
const ASSESSMENT_FIELDS: &str = "kind,insurer,effective_date,source_event_id,acquired_on,ended_on,requested_acquisition_on,applicability_facts,birth_date,employment_type,nationality,action,ei_action,acquisition_filed,recording_held";
const ENDED_ON: &str = "CASE WHEN (SELECT exits FROM presence) THEN (SELECT min(CASE WHEN h.event_type='GROUP_TRANSFER' THEN h.effective_date::date-1 ELSE h.effective_date::date END)::text FROM employee_lifecycle_events h WHERE h.org_id=l.org_id AND h.employee_id=l.employee_id AND h.event_type IN ('TERMINATE','OFFBOARD','GROUP_TRANSFER') AND h.state IN ('APPLIED','SCHEDULED') AND h.effective_date::date>l.source_on AND NOT EXISTS(SELECT 1 FROM employee_lifecycle_events v WHERE v.org_id=h.org_id AND v.voids_event_id=h.id AND v.state='APPLIED')) END";
const CASE_ID: &str = "CASE WHEN f.id IS NOT NULL THEN (SELECT i.case_id FROM lifecycle_case_items i JOIN lifecycle_cases c ON c.org_id=i.org_id AND c.id=i.case_id WHERE i.org_id=l.org_id AND c.employee_id=l.employee_id AND i.filing_obligation_id=f.id AND c.state<>'CANCELLED' ORDER BY c.opened_at DESC LIMIT 1) END";
const WORKPLACE_NAME: &str = "(SELECT w.name FROM workplace_revisions w WHERE w.org_id=l.org_id AND w.workplace_id=ea.workplace_id AND w.effective_from<=l.placement_date::date ORDER BY w.effective_from DESC,w.version DESC LIMIT 1)";
const FILING_FACTS: &str = "CASE WHEN (SELECT receipts FROM presence) THEN (SELECT r.applicability_facts FROM insurance_filing_records r WHERE r.org_id=l.org_id AND (r.event_id=l.id OR r.request_id=l.id) AND r.insurer=l.insurer AND r.filing_kind=l.kind AND r.applicability_facts IS NOT NULL ORDER BY r.version DESC LIMIT 1) END";
const EI_ACTION: &str = "CASE WHEN (SELECT receipts FROM presence) THEN (SELECT r.action FROM insurance_filing_records r WHERE r.org_id=l.org_id AND (r.event_id=l.id OR r.request_id=l.id) AND r.insurer='EI' AND r.filing_kind=l.kind ORDER BY r.version DESC LIMIT 1) END";
const REQUESTED_ON: &str = "CASE WHEN (SELECT requests FROM presence) THEN (SELECT min(r.anchor_on)::text FROM insurance_filing_requests r WHERE r.org_id=l.org_id AND r.source_event_id=l.id AND r.filing_kind='ACQUIRE_REQUESTED') END";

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

/// What the list says of one filing. `acquired`: the acquisition a loss belongs to was reported.
pub(crate) struct Answer {
    pub(crate) applicability: Applicability,
    pub(crate) state: &'static str,
    pub(crate) acquired: bool,
}

/// What the list says of every filing of the sources in `asked` ([`inbox_id`]), whether it applies and its state, for
/// any number of people and no matter who asks. The case of an exit without its event yet is a source too. A filing
/// that the list leaves out has no answer.
pub(crate) async fn answers(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    asked: Vec<String>,
    register: &StatutoryRegister,
) -> Result<HashMap<String, Answer>, HrError> {
    sqlx::query("SET LOCAL jit = off")
        .execute(tx.as_mut())
        .await?;
    let reader = Reader {
        org,
        reach: HrReach::All,
        reported_exits: true,
    };
    let query = FilingQuery::default();
    let rows = rows_for(tx, &reader, &query, register, true, Some(asked), None).await?;
    let mut answers = HashMap::new();
    for row in rows {
        if let Some(filing) = super::filing_read::assessment(&row, register)? {
            for id in row.try_get::<Vec<String>, _>("inbox_ids")? {
                let answer = Answer {
                    applicability: filing.applicability.clone(),
                    state: filing.state,
                    acquired: row.try_get("acquisition_filed")?,
                };
                answers.insert(id, answer);
            }
        }
    }
    Ok(answers)
}

pub(crate) fn inbox_id(kind: &str, insurer: &str, source: Uuid) -> String {
    format!("insurance_filing_{kind}_{insurer}:{source}")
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
        None => super::filing_boundary::load(tx, reader.org).await?,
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
