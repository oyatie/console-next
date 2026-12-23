// SPDX-License-Identifier: LicenseRef-Proprietary
//! When the current employment started, defined once for every reader. The lifecycle ledger is
//! append-only, so the opening event keeps the date that was entered; a corrected hire date
//! (`employees.hire_date`, with its `employee_corrections` row) is the fact, and readers present it
//! for that event through these fragments. `$l` names a row of `employee_lifecycle_events`.

/// `$l` is voided: a voiding event that was not cancelled and did not fail.
#[macro_export]
macro_rules! event_voided {
    ($l:literal) => {
        concat!(
            " EXISTS (SELECT 1 FROM employee_lifecycle_events v WHERE v.org_id = ",
            $l,
            ".org_id AND v.employee_id = ",
            $l,
            ".employee_id AND v.voids_event_id = ",
            $l,
            ".id AND v.state NOT IN ('CANCELLED', 'APPLY_FAILED')) "
        )
    };
}

/// `$l` opens an employment: an ONBOARD, or a REHIRE that starts work (a REHIRE into PRE_HIRE
/// only registers the person; their SCHEDULED ONBOARD opens it).
#[macro_export]
macro_rules! opening_event {
    ($l:literal) => {
        concat!(
            " (",
            $l,
            ".event_type = 'ONBOARD' OR (",
            $l,
            ".event_type = 'REHIRE' AND ",
            $l,
            ".to_status <> 'PRE_HIRE')) "
        )
    };
}

/// `$l` is the applied, unvoided opening event of the person's current employment: no later
/// applied, unvoided ONBOARD or REHIRE follows it.
#[macro_export]
macro_rules! current_opening_event {
    ($l:literal) => {
        concat!(
            " (",
            $l,
            ".state = 'APPLIED' AND",
            $crate::opening_event!($l),
            "AND NOT",
            $crate::event_voided!($l),
            "AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events o WHERE o.org_id = ",
            $l,
            ".org_id AND o.employee_id = ",
            $l,
            ".employee_id AND o.id <> ",
            $l,
            ".id AND o.event_type IN ('ONBOARD', 'REHIRE') AND o.state = 'APPLIED' \
             AND (o.effective_date, o.created_at) > (",
            $l,
            ".effective_date, ",
            $l,
            ".created_at) AND NOT",
            $crate::event_voided!("o"),
            ")) "
        )
    };
}

/// The person's hire date as it stands now.
#[macro_export]
macro_rules! current_hire_date {
    ($l:literal) => {
        concat!(
            " (SELECT x.hire_date FROM employees x WHERE x.org_id = ",
            $l,
            ".org_id AND x.id = ",
            $l,
            ".employee_id) "
        )
    };
}

/// `$l` is the current opening event and its hire date was corrected to another date since it was
/// recorded (an opening event is never corrected or rescinded itself). The cheap date test runs
/// first: almost no event differs from its person's hire date.
#[macro_export]
macro_rules! hire_date_corrected {
    ($l:literal) => {
        concat!(
            " (",
            $l,
            ".event_type IN ('ONBOARD', 'REHIRE') AND",
            $crate::current_hire_date!($l),
            "<> ",
            $l,
            ".effective_date \
             AND EXISTS (SELECT 1 FROM employee_corrections hc WHERE hc.org_id = ",
            $l,
            ".org_id AND hc.employee_id = ",
            $l,
            ".employee_id AND hc.field = 'hire_date' \
             AND hc.created_at >= ",
            $l,
            ".created_at) AND",
            $crate::current_opening_event!($l),
            ") "
        )
    };
}

/// The date `$l` presents: the corrected hire date for the current opening event, else its own.
#[macro_export]
macro_rules! event_on {
    ($l:literal) => {
        concat!(
            " (CASE WHEN ",
            $l,
            ".event_type NOT IN ('ONBOARD', 'REHIRE') THEN ",
            $l,
            ".effective_date WHEN",
            $crate::hire_date_corrected!($l),
            "THEN",
            $crate::current_hire_date!($l),
            "ELSE ",
            $l,
            ".effective_date END) "
        )
    };
}

/// A social-insurance acquisition for `$l` was reported to some insurer: the latest record of an
/// insurer's ACQUIRE for the event is COMPLETE. A reported date stays as reported.
#[macro_export]
macro_rules! acquisition_filed {
    ($l:literal) => {
        concat!(
            " EXISTS (SELECT 1 FROM insurance_filing_records fr WHERE fr.org_id = ", $l,
            ".org_id AND fr.event_id = ", $l, ".id AND fr.filing_kind = 'ACQUIRE' \
             AND fr.action = 'COMPLETE' AND fr.version = (SELECT max(fv.version) \
             FROM insurance_filing_records fv WHERE fv.org_id = fr.org_id AND fv.event_id = fr.event_id \
             AND fv.filing_kind = fr.filing_kind AND fv.insurer = fr.insurer)) "
        )
    };
}

/// `$l` opened an employment whose hire date was never recorded (`$hired` is the person's now), so it
/// holds the day the record was made: no acquisition can be counted from it. A rehire writes the next
/// employment's date over the person's, and leaves this one's, where known, on its exit. A start HR
/// recorded itself (it leaves a status), or one already filed with `$insurer` (an assessment files nothing),
/// stands on its own date.
#[macro_export]
macro_rules! hire_day_unrecorded {
    ($l:literal, $hired:literal, $insurer:literal) => {
        concat!(
            " (",
            $l,
            ".event_type = 'ONBOARD' AND ",
            $l,
            ".from_status IS NULL AND (",
            $hired,
            " IS NULL OR EXISTS (SELECT 1 FROM employee_exit_cases xc JOIN employee_lifecycle_events rh \
               ON rh.org_id = xc.org_id AND rh.employee_id = xc.employee_id AND rh.event_type = 'REHIRE' \
               AND rh.state = 'APPLIED' AND rh.created_at > xc.created_at WHERE xc.org_id = ",
            $l,
            ".org_id AND xc.employee_id = ",
            $l,
            ".employee_id AND xc.exit_lifecycle_event_id IS NOT NULL AND xc.notice_service_start IS NULL)) \
             AND NOT EXISTS (SELECT 1 FROM insurance_filing_records fr WHERE fr.org_id = ",
            $l,
            ".org_id AND fr.event_id = ",
            $l,
            ".id AND fr.filing_kind = 'ACQUIRE' AND fr.action IN ('COMPLETE', 'NOT_APPLICABLE') AND fr.insurer = ",
            $insurer,
            ")) "
        )
    };
}

/// The worker asked for `$l`'s acquisition themselves, which only employment insurance takes: that
/// request sets a clock of its own.
#[macro_export]
macro_rules! acquisition_requested {
    ($l:literal, $insurer:literal) => {
        concat!(
            " (",
            $insurer,
            " = 'EI' AND EXISTS (SELECT 1 FROM insurance_filing_requests fq WHERE fq.org_id = ",
            $l,
            ".org_id AND fq.source_event_id = ",
            $l,
            ".id AND fq.filing_kind = 'ACQUIRE_REQUESTED')) "
        )
    };
}

/// The date `$l` files under: [`event_on`] unless its acquisition was already reported.
#[macro_export]
macro_rules! filing_event_on {
    ($l:literal) => {
        concat!(
            " (CASE WHEN ",
            $l,
            ".event_type NOT IN ('ONBOARD', 'REHIRE') THEN ",
            $l,
            ".effective_date WHEN",
            $crate::hire_date_corrected!($l),
            "AND NOT",
            $crate::acquisition_filed!($l),
            "THEN",
            $crate::current_hire_date!($l),
            "ELSE ",
            $l,
            ".effective_date END) "
        )
    };
}

/// The start of employment period `h` (an `employment_heads` row of employee `e`): the employee's
/// corrected hire date for the period that hire date opened, the latest one not opened by a group
/// transfer and followed by no rehire, else the period's own. A group transfer never rewrites the
/// hire date, so its period (and the receiving entity's readers) keeps its own start. Periods keep
/// the exit they were backfilled with, so an exit since then does not end the current one.
/// Aliases are unusual (`rh`): the register rewrites `r.` text after this.
#[macro_export]
macro_rules! employment_start {
    () => {
        concat!(
            " (CASE WHEN h.cause IS DISTINCT FROM 'GROUP_TRANSFER' AND NOT EXISTS (SELECT 1 FROM employment_heads n \
               WHERE n.org_id = h.org_id AND n.employee_id = h.employee_id AND n.hire_date > h.hire_date \
               AND n.cause IS DISTINCT FROM 'GROUP_TRANSFER') \
             AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events rh WHERE rh.org_id = h.org_id \
               AND rh.employee_id = h.employee_id AND rh.event_type = 'REHIRE' AND rh.state = 'APPLIED' \
               AND entity_try_iso_date(rh.effective_date) > h.hire_date AND NOT",
            $crate::event_voided!("rh"),
            ") THEN COALESCE(e.hire_on, h.hire_date) ELSE h.hire_date END) "
        )
    };
}
