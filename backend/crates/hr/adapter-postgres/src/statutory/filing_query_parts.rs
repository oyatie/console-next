// SPDX-License-Identifier: LicenseRef-Proprietary
//! The fixed parts of the list's query: who is not insured through this company, its joins and a task's columns.
use super::FilingQuery;
use console_hr_domain::profile::enums::{EmploymentType, WorkerClassification};
use sqlx::{Postgres, QueryBuilder};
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
pub(in crate::statutory) fn non_employee_types_sql() -> String {
    format!("'{{{}}}'::text[]", non_employee_types().join(","))
}
/// The CTEs `recorded`, `rules`, `events` and `made`, the last one left open. What the rules make of an event follows
/// from its kind and day alone, so they are applied once to each kind and day there is and not to every event: whole
/// companies are hired on one day, and about a hundred rules are in force. `only`: just these events.
pub(super) fn push_made(
    q: &mut QueryBuilder<Postgres>,
    query: &FilingQuery,
    rules: serde_json::Value,
    lightweight: bool,
    only: Option<Vec<Uuid>>,
) {
    q.push(
        "), recorded AS MATERIALIZED (SELECT COALESCE(event_id,request_id) AS id FROM insurance_filing_records WHERE org_id=(SELECT org_id FROM boundary) \
           UNION SELECT source_event_id FROM insurance_filing_requests WHERE org_id=(SELECT org_id FROM boundary)), \
         rules AS MATERIALIZED (SELECT DISTINCT * FROM jsonb_to_recordset(",
    );
    q.push_bind(rules).push(
        ") AS r(event_from date,event_until date,recording_held boolean,requires_workplace_change boolean,\
         trigger_event_kinds text[],filing_kind text,insurer text,is_age boolean,earliest_event_on date) WHERE true",
    );
    if query.kind.is_none() && (query.inbox_scan_limit.is_some() || lightweight) {
        // Birthday tasks use a companion read.
        q.push(" AND r.filing_kind <> 'AGE60'");
    }
    for (column, value) in [
        ("r.insurer", query.insurer.as_ref()),
        ("r.filing_kind", query.kind.as_ref()),
    ] {
        if let Some(value) = value {
            q.push(" AND ").push(column).push(" = ").push_bind(value);
        }
    }
    q.push(EVENTS);
    if let Some(only) = only {
        // A bound array is a plain filter the planner pushes into each `sources` branch, so only these events resolve
        // their filing date; a join to the unnested keys resolved them all.
        q.push(" WHERE l.id = ANY(").push_bind(only).push(")");
    }
    q.push(MADE);
}
const EVENTS: &str = "), events AS MATERIALIZED (SELECT l.*,COALESCE(l.request_kind,'') AS asked,l.id IN (SELECT id FROM recorded) AS recorded, \
   l.to_workplace_id IS NOT NULL AND (SELECT a.workplace_id FROM employment_assignments a WHERE a.org_id=l.org_id AND a.employee_id=l.employee_id \
     AND a.superseded_at IS NULL AND a.valid_from<l.effective_date::date ORDER BY a.valid_from DESC LIMIT 1) IS DISTINCT FROM l.to_workplace_id AS moved \
   FROM sources l";
const MADE: &str = "), made AS MATERIALIZED (SELECT d.event_type,d.effective_date,d.asked,d.moved,r.filing_kind AS k,r.recording_held,anchor.event_on, \
     (r.earliest_event_on IS NULL OR anchor.event_on>=r.earliest_event_on) AS in_time,array_agg(DISTINCT r.insurer) AS insurers \
   FROM (SELECT DISTINCT event_type,effective_date,asked,moved FROM events) d CROSS JOIN rules r \
   CROSS JOIN LATERAL (SELECT d.effective_date::date-(d.event_type='GROUP_TRANSFER' AND r.filing_kind='LOSE')::int AS event_on) anchor \
   WHERE ((r.event_from<=anchor.event_on \
     AND (r.event_until IS NULL OR anchor.event_on<r.event_until)) OR r.is_age) \
     AND (NOT r.requires_workplace_change OR d.moved) \
     AND (d.event_type=ANY(r.trigger_event_kinds) OR (d.event_type='STATUTORY_REQUEST' AND r.filing_kind=d.asked)) \
   GROUP BY d.event_type,d.effective_date,d.asked,d.moved,r.filing_kind,r.recording_held,anchor.event_on,in_time";
/// The filings of each event, a row for each insurer. `together`: an acquisition nothing was recorded or asked for yet
/// is one row for all its `insurers` instead, without an `insurer`: the rest of the row is the same for each.
pub(super) fn push_rule_joins(q: &mut QueryBuilder<Postgres>, together: bool) {
    q.push(
        " JOIN made rule ON rule.event_type=l.event_type AND rule.effective_date=l.effective_date AND rule.asked=l.asked AND rule.moved=l.moved \
           AND (rule.in_time OR l.recorded) \
          CROSS JOIN LATERAL (",
    )
    .push(if together {
        "SELECT NULL::text AS insurer,rule.insurers WHERE rule.k='ACQUIRE' AND NOT l.recorded UNION ALL \
         SELECT one.insurer,ARRAY[one.insurer] FROM unnest(rule.insurers) one(insurer) WHERE rule.k<>'ACQUIRE' OR l.recorded"
    } else {
        "SELECT one.insurer,ARRAY[one.insurer] AS insurers FROM unnest(rule.insurers) one(insurer)"
    })
    .push(RULE_FACTS);
}
const RULE_FACTS: &str = ") agency CROSS JOIN LATERAL (SELECT rule.k) kind \
 CROSS JOIN LATERAL (SELECT x.id, x.org_id, x.name, x.employee_number, x.home_branch_id, \
   CASE WHEN kind.k IN ('LOSE','SEPARATION_CERTIFICATE') THEN COALESCE(l.from_org_unit_id, x.org_unit_id) \
        ELSE COALESCE(l.to_org_unit_id, x.org_unit_id) END AS org_unit_id) e \
 LEFT JOIN employee_employment_profiles profile ON profile.org_id=x.org_id AND profile.employee_id=x.id \
 LEFT JOIN age_facts assessment ON assessment.source_id=l.id AND assessment.insurer=agency.insurer AND assessment.filing_kind=kind.k \
";
pub(super) fn push_placement(q: &mut QueryBuilder<Postgres>, only_for_time_zone: bool) {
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
pub(super) const FILING: &str = " LEFT JOIN filing_obligations f ON f.org_id=l.org_id AND f.event_id=l.id AND f.filing_kind=kind.k AND f.insurer=agency.insurer \
";

// Group identical legal inputs before decoding; retain each task's own server identity.
pub(super) const ASSESSMENT_FIELDS: &str = "kind,insurers,effective_date,source_event_id,acquired_on,ended_on,requested_acquisition_on,applicability_facts,birth_date,employment_type,nationality,action,ei_action,acquisition_filed,recording_held";
pub(super) const ENDED_ON: &str = "CASE WHEN (SELECT exits FROM presence) THEN (SELECT min(CASE WHEN h.event_type='GROUP_TRANSFER' THEN h.effective_date::date-1 ELSE h.effective_date::date END)::text FROM employee_lifecycle_events h WHERE h.org_id=l.org_id AND h.employee_id=l.employee_id AND h.event_type IN ('TERMINATE','OFFBOARD','GROUP_TRANSFER') AND h.state IN ('APPLIED','SCHEDULED') AND h.effective_date::date>l.source_on AND NOT EXISTS(SELECT 1 FROM employee_lifecycle_events v WHERE v.org_id=h.org_id AND v.voids_event_id=h.id AND v.state='APPLIED')) END";
pub(super) const CASE_ID: &str = "CASE WHEN f.id IS NOT NULL THEN (SELECT i.case_id FROM lifecycle_case_items i JOIN lifecycle_cases c ON c.org_id=i.org_id AND c.id=i.case_id WHERE i.org_id=l.org_id AND c.employee_id=l.employee_id AND i.filing_obligation_id=f.id AND c.state<>'CANCELLED' ORDER BY c.opened_at DESC LIMIT 1) END";
pub(super) const WORKPLACE_NAME: &str = "(SELECT w.name FROM workplace_revisions w WHERE w.org_id=l.org_id AND w.workplace_id=ea.workplace_id AND w.effective_from<=l.placement_date::date ORDER BY w.effective_from DESC,w.version DESC LIMIT 1)";
pub(super) const FILING_FACTS: &str = "CASE WHEN l.recorded THEN (SELECT r.applicability_facts FROM insurance_filing_records r WHERE r.org_id=l.org_id AND (r.event_id=l.id OR r.request_id=l.id) AND r.insurer=l.insurer AND r.filing_kind=l.kind AND r.applicability_facts IS NOT NULL ORDER BY r.version DESC LIMIT 1) END";
pub(super) const EI_ACTION: &str = "CASE WHEN l.recorded THEN (SELECT r.action FROM insurance_filing_records r WHERE r.org_id=l.org_id AND (r.event_id=l.id OR r.request_id=l.id) AND r.insurer='EI' AND r.filing_kind=l.kind ORDER BY r.version DESC LIMIT 1) END";
pub(super) const REQUESTED_ON: &str = "CASE WHEN l.recorded THEN (SELECT min(r.anchor_on)::text FROM insurance_filing_requests r WHERE r.org_id=l.org_id AND r.source_event_id=l.id AND r.filing_kind='ACQUIRE_REQUESTED') END";
