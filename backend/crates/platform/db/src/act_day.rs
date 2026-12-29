// SPDX-License-Identifier: LicenseRef-Proprietary
//! The day from which a recorded change of employment counts when several are put in order.

/// The day of the lifecycle event `$l`: its own, but for the act that opened the employment. A hire
/// counts from the hire date, corrected since or not. The act that gave somebody their first legal
/// entity and workplace, or its correction, carries the day it was typed, while the placement may
/// run from the hire date: it counts from the placement's first day, unless it was recorded after a
/// transfer of a later day than that, which it then replaced.
#[macro_export]
macro_rules! act_day {
    ($l:literal) => {
        concat!(
            " LEAST(entity_try_iso_date(",
            $l,
            ".effective_date), (SELECT CASE \
               WHEN x.kind IN ('ONBOARD', 'REHIRE') THEN \
                 (SELECT p.hire_on FROM employees p WHERE p.org_id = x.org AND p.id = x.person) \
               WHEN x.kind = 'TRANSFER' AND EXISTS ( \
                 WITH RECURSIVE act AS (SELECT x.id, x.corrects \
                   UNION SELECT o.id, o.voids_event_id FROM employee_lifecycle_events o \
                     JOIN act ON o.org_id = x.org AND o.employee_id = x.person AND o.id = act.corrects) \
                 SELECT 1 FROM employment_assignments f JOIN act ON act.id = f.command_id \
                 WHERE f.org_id = x.org AND f.employee_id = x.person AND f.cause IN ('HIRE', 'SETUP_BIND')) \
               THEN (SELECT min(f.valid_from) FROM employment_assignments f \
                 WHERE f.org_id = x.org AND f.employee_id = x.person AND f.superseded_at IS NULL \
                 HAVING NOT EXISTS (SELECT 1 FROM employee_lifecycle_events o \
                   WHERE o.org_id = x.org AND o.employee_id = x.person AND o.state = 'APPLIED' \
                     AND o.event_type IN ('TRANSFER', 'GROUP_TRANSFER') \
                     AND COALESCE(o.applied_at, o.created_at) < x.recorded_at \
                     AND entity_try_iso_date(o.effective_date) > min(f.valid_from) \
                     AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events v \
                       WHERE v.org_id = o.org_id AND v.voids_event_id = o.id))) END \
             FROM (SELECT ",
            $l,
            ".org_id AS org, ",
            $l,
            ".employee_id AS person, ",
            $l,
            ".event_type AS kind, ",
            $l,
            ".id AS id, ",
            $l,
            ".voids_event_id AS corrects, COALESCE(",
            $l,
            ".applied_at, ",
            $l,
            ".created_at) AS recorded_at) x)) "
        )
    };
}
