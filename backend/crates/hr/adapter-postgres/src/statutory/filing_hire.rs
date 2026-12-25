// SPDX-License-Identifier: LicenseRef-Proprietary
//! The corrected hire date in the filing reads (`directory/employment_start.rs`): an unreported
//! acquisition files under it; a reported one keeps its date and names the correction.

/// `filing_event_on!` for `$l`, read only for a person whose hire date was ever corrected
/// (`hire_corrected`, from [`SOURCES`]): any other event files under its own date, and a hashed set
/// keeps the per-person correction reads off every other event.
macro_rules! followed_on {
    ($l:literal) => {
        concat!(
            " (CASE WHEN ",
            $l,
            ".employee_id IN (SELECT employee_id FROM hire_corrected) THEN",
            crate::filing_event_on!($l),
            "ELSE ",
            $l,
            ".effective_date END) "
        )
    };
}

/// The openings `h` of the employment that `l` belongs to, the latest of which acquired its insurance.
macro_rules! openings {
    () => {
        concat!(
            " FROM employee_lifecycle_events h WHERE h.org_id=l.org_id AND h.employee_id=l.employee_id AND h.event_type IN ('ONBOARD','REHIRE','GROUP_TRANSFER') AND h.state='APPLIED' AND",
            followed_on!("h"),
            "::date<=l.placement_date::date AND (l.source_type<>'GROUP_TRANSFER' OR l.kind NOT IN ('LOSE','SEPARATION_CERTIFICATE') OR",
            followed_on!("h"),
            "::date<l.placement_date::date) AND NOT",
            crate::event_voided!("h")
        )
    };
}

pub(super) const ACQUIRED_ON: &str = concat!(
    "(SELECT max(",
    followed_on!("h"),
    "::date)::text",
    openings!(),
    ")"
);
/// Whether that acquisition was reported to the loss's insurer. The report to employment insurance also covers
/// accident insurance.
pub(super) const ACQUISITION_FILED: &str = concat!(
    "(l.kind='LOSE' AND (SELECT receipts FROM presence) AND COALESCE((SELECT \
       EXISTS(SELECT 1 FROM insurance_filing_records r WHERE r.org_id=h.org_id AND r.event_id=h.id AND r.filing_kind='ACQUIRE' \
         AND (r.insurer=l.insurer OR (r.insurer='EI' AND l.insurer='IACI')) AND r.action='COMPLETE' AND NOT EXISTS(SELECT 1 FROM insurance_filing_records later \
           WHERE later.org_id=r.org_id AND later.event_id=r.event_id AND later.filing_kind=r.filing_kind \
             AND later.insurer=r.insurer AND later.version>r.version))",
    openings!(),
    " ORDER BY",
    followed_on!("h"),
    "::date DESC,h.created_at DESC LIMIT 1),false))"
);
/// The `hire_corrected`, `hire_follow` and `sources` CTEs, the last one left open: lifecycle events and filing requests. An
/// unreported opening event files under the corrected hire date, placed where the employment first
/// worked (its assignment starts on the entered date). Only corrected people's opening events resolve
/// the date (`hire_follow`); kept out of `sources`, its per-event reads neither run nor weigh on the
/// planner's costs for the rest of the tenant's events.
pub(super) const SOURCES: &str = concat!(
    "hire_corrected AS MATERIALIZED (SELECT employee_id FROM employee_corrections WHERE org_id=(SELECT org_id FROM boundary) AND field='hire_date'), \
     hire_follow AS MATERIALIZED (SELECT l.id,",
    crate::filing_event_on!("l"),
    "AS on_date FROM employee_lifecycle_events l WHERE l.org_id=(SELECT org_id FROM boundary) AND l.event_type IN ('ONBOARD','REHIRE') \
       AND l.employee_id IN (SELECT employee_id FROM hire_corrected)), \
     sources AS (SELECT l.id,l.org_id,l.employee_id,l.event_type,l.state,COALESCE(f.on_date,l.effective_date) AS effective_date,l.created_at,l.from_org_unit_id,l.to_org_unit_id,l.to_workplace_id,l.from_status,NULL::text AS request_kind,NULL::uuid AS source_event_id,GREATEST(f.on_date,l.effective_date) AS placement_date,l.event_type AS source_type,l.id AS voidable_event_id \
       FROM employee_lifecycle_events l LEFT JOIN hire_follow f ON f.id=l.id WHERE l.org_id=(SELECT org_id FROM boundary) UNION ALL \
     SELECT r.id,r.org_id,r.employee_id,'STATUTORY_REQUEST',p.state,r.anchor_on::text,r.created_at,p.from_org_unit_id,p.to_org_unit_id,p.to_workplace_id,p.from_status,r.filing_kind,r.source_event_id,p.effective_date,p.event_type,r.source_event_id FROM insurance_filing_requests r JOIN employee_lifecycle_events p ON p.org_id=r.org_id AND p.id=r.source_event_id WHERE r.filing_kind<>'ACQUIRE_REQUESTED' AND r.org_id=(SELECT org_id FROM boundary)"
);
/// An exit that is reported and has no event yet, as one more of [`SOURCES`]: its case stands for the event to come.
pub(super) const REPORTED_EXITS: &str = " UNION ALL SELECT x.id,x.org_id,x.employee_id,'TERMINATE','SCHEDULED',x.effective_exit_date::text,x.created_at,NULL,NULL,NULL,NULL,NULL,NULL,x.effective_exit_date::text,'TERMINATE',NULL \
    FROM employee_exit_cases x WHERE x.org_id=(SELECT org_id FROM boundary) AND x.exit_lifecycle_event_id IS NULL";
/// An acquisition already reported under the entered date, for a hire date corrected since: the corrected date.
pub(super) const CORRECTED_HIRE: &str = concat!(
    "(SELECT",
    crate::current_hire_date!("ev"),
    "FROM employee_lifecycle_events ev WHERE ev.org_id=l.org_id AND ev.id=l.id AND l.kind='ACQUIRE' \
     AND l.employee_id IN (SELECT employee_id FROM hire_corrected) AND",
    crate::hire_date_corrected!("ev"),
    "AND",
    crate::acquisition_filed!("ev"),
    ") AS corrected_hire_date,"
);

/// Which of a source's filings are listed: in force, not voided, and with a day to count from.
pub(super) const WHERE: &str = concat!(
    " WHERE l.state IN ('APPLIED','SCHEDULED') AND x.voided_at IS NULL \
   AND (rule.earliest_event_on IS NULL OR rule.event_on >= rule.earliest_event_on \
     OR (kind.k='ACQUIRE' AND",
    crate::acquisition_requested!("l", "agency.insurer"),
    ")) \
   AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events v \
     WHERE v.org_id = l.org_id AND v.voids_event_id IS NOT NULL AND v.voids_event_id = l.voidable_event_id AND v.state = 'APPLIED') \
   AND NOT (kind.k='ACQUIRE' AND",
    crate::hire_day_unrecorded!("l", "x.hire_date", "agency.insurer"),
    "AND NOT",
    crate::acquisition_requested!("l", "agency.insurer"),
    ")"
);
