// SPDX-License-Identifier: LicenseRef-Proprietary
//! The fixed parts of the list's query: who is not insured through this company, its joins and a task's columns.
use console_hr_domain::profile::enums::{EmploymentType, WorkerClassification};
use sqlx::{Postgres, QueryBuilder};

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
pub(super) const RULE_JOINS: &str = " LEFT JOIN LATERAL (SELECT a.workplace_id FROM employment_assignments a WHERE a.org_id=l.org_id AND a.employee_id=l.employee_id \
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
pub(super) const ASSESSMENT_FIELDS: &str = "kind,insurer,effective_date,source_event_id,acquired_on,ended_on,requested_acquisition_on,applicability_facts,birth_date,employment_type,nationality,action,ei_action,acquisition_filed,recording_held";
pub(super) const ENDED_ON: &str = "CASE WHEN (SELECT exits FROM presence) THEN (SELECT min(CASE WHEN h.event_type='GROUP_TRANSFER' THEN h.effective_date::date-1 ELSE h.effective_date::date END)::text FROM employee_lifecycle_events h WHERE h.org_id=l.org_id AND h.employee_id=l.employee_id AND h.event_type IN ('TERMINATE','OFFBOARD','GROUP_TRANSFER') AND h.state IN ('APPLIED','SCHEDULED') AND h.effective_date::date>l.source_on AND NOT EXISTS(SELECT 1 FROM employee_lifecycle_events v WHERE v.org_id=h.org_id AND v.voids_event_id=h.id AND v.state='APPLIED')) END";
pub(super) const CASE_ID: &str = "CASE WHEN f.id IS NOT NULL THEN (SELECT i.case_id FROM lifecycle_case_items i JOIN lifecycle_cases c ON c.org_id=i.org_id AND c.id=i.case_id WHERE i.org_id=l.org_id AND c.employee_id=l.employee_id AND i.filing_obligation_id=f.id AND c.state<>'CANCELLED' ORDER BY c.opened_at DESC LIMIT 1) END";
pub(super) const WORKPLACE_NAME: &str = "(SELECT w.name FROM workplace_revisions w WHERE w.org_id=l.org_id AND w.workplace_id=ea.workplace_id AND w.effective_from<=l.placement_date::date ORDER BY w.effective_from DESC,w.version DESC LIMIT 1)";
pub(super) const FILING_FACTS: &str = "CASE WHEN (SELECT receipts FROM presence) THEN (SELECT r.applicability_facts FROM insurance_filing_records r WHERE r.org_id=l.org_id AND (r.event_id=l.id OR r.request_id=l.id) AND r.insurer=l.insurer AND r.filing_kind=l.kind AND r.applicability_facts IS NOT NULL ORDER BY r.version DESC LIMIT 1) END";
pub(super) const EI_ACTION: &str = "CASE WHEN (SELECT receipts FROM presence) THEN (SELECT r.action FROM insurance_filing_records r WHERE r.org_id=l.org_id AND (r.event_id=l.id OR r.request_id=l.id) AND r.insurer='EI' AND r.filing_kind=l.kind ORDER BY r.version DESC LIMIT 1) END";
pub(super) const REQUESTED_ON: &str = "CASE WHEN (SELECT requests FROM presence) THEN (SELECT min(r.anchor_on)::text FROM insurance_filing_requests r WHERE r.org_id=l.org_id AND r.source_event_id=l.id AND r.filing_kind='ACQUIRE_REQUESTED') END";
