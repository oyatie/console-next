// SPDX-License-Identifier: LicenseRef-Proprietary
//! The corrected hire date in the filing reads (`directory/employment_start.rs`): an unreported
//! acquisition files under it; a reported one keeps its date and names the correction.

pub(super) const ACQUIRED_ON: &str = concat!(
    "(SELECT max(",
    crate::filing_event_on!("h"),
    "::date)::text FROM employee_lifecycle_events h WHERE h.org_id=l.org_id AND h.employee_id=l.employee_id AND h.event_type IN ('ONBOARD','REHIRE','GROUP_TRANSFER') AND h.state='APPLIED' AND",
    crate::filing_event_on!("h"),
    "::date<=l.placement_date::date AND (l.source_type<>'GROUP_TRANSFER' OR l.kind NOT IN ('LOSE','SEPARATION_CERTIFICATE') OR",
    crate::filing_event_on!("h"),
    "::date<l.placement_date::date) AND NOT",
    crate::event_voided!("h"),
    ")"
);
/// The `sources` CTE: lifecycle events and filing requests. An unreported opening event files under
/// the corrected hire date, placed where the employment first worked (its assignment starts on the
/// entered date).
pub(super) const SOURCES: &str = concat!(
    "sources AS (SELECT l.id,l.org_id,l.employee_id,l.event_type,l.state,d.on_date AS effective_date,l.created_at,l.from_org_unit_id,l.to_org_unit_id,l.to_workplace_id,NULL::text AS request_kind,NULL::uuid AS source_event_id,GREATEST(d.on_date,l.effective_date) AS placement_date,l.event_type AS source_type,l.id AS voidable_event_id FROM employee_lifecycle_events l CROSS JOIN LATERAL (SELECT",
    crate::filing_event_on!("l"),
    "AS on_date) d WHERE l.org_id=(SELECT org_id FROM boundary) UNION ALL \
     SELECT r.id,r.org_id,r.employee_id,'STATUTORY_REQUEST',p.state,r.anchor_on::text,r.created_at,p.from_org_unit_id,p.to_org_unit_id,p.to_workplace_id,r.filing_kind,r.source_event_id,p.effective_date,p.event_type,r.source_event_id FROM insurance_filing_requests r JOIN employee_lifecycle_events p ON p.org_id=r.org_id AND p.id=r.source_event_id WHERE r.filing_kind<>'ACQUIRE_REQUESTED' AND r.org_id=(SELECT org_id FROM boundary)), "
);
/// An acquisition already reported under the entered date, for a hire date corrected since: the corrected date.
pub(super) const CORRECTED_HIRE: &str = concat!(
    "(SELECT",
    crate::current_hire_date!("ev"),
    "FROM employee_lifecycle_events ev WHERE ev.org_id=l.org_id AND ev.id=l.id AND l.kind='ACQUIRE' AND",
    crate::hire_date_corrected!("ev"),
    "AND",
    crate::acquisition_filed!("ev"),
    ") AS corrected_hire_date,"
);
