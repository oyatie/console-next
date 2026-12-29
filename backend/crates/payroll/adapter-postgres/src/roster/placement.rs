// SPDX-License-Identifier: LicenseRef-Proprietary
//! Each line's legal entity, workplace and department as of its run's period end,
//! and the legal entity name the line prints.
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// The placement of each line of `$lines` (a relation with the line columns `id`, `org_id`,
/// `run_id`, `employee_id`, `legal_entity_id` and `employee_company`) in run `$2` of org `$1`.
macro_rules! placement_rows {
    ($lines:literal) => { concat!(r#"
    SELECT dl.id, a.legal_entity_id, a.workplace_id,
           COALESCE(mv.org_unit_id, e.org_unit_id) AS org_unit_id,
           CASE WHEN a.legal_entity_id IS NOT NULL THEN COALESCE(entity.name, 'UNKNOWN_COMPANY')
                WHEN dl.legal_entity_id IS NULL THEN dl.employee_company
                ELSE 'UNKNOWN_COMPANY' END AS company
    FROM "#, $lines, r#" dl
    JOIN payroll_draft_runs r ON r.org_id = dl.org_id AND r.id = dl.run_id
    LEFT JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id
    JOIN employees e ON e.org_id = dl.org_id AND e.id = dl.employee_id
    LEFT JOIN LATERAL (
        -- An import run's line shows the person was paid in the period, so when
        -- every assignment starts later (a start date filled in from when the
        -- record was created) the earliest is the best placement known.
        SELECT x.legal_entity_id, x.workplace_id FROM employment_assignments x
        WHERE x.org_id = e.org_id AND x.employee_id = e.id AND x.superseded_at IS NULL
          AND (g.legal_entity_id IS NULL
               OR x.legal_entity_id = g.legal_entity_id AND x.valid_from <= r.period_end)
        ORDER BY x.valid_from <= r.period_end DESC,
                 CASE WHEN x.valid_from <= r.period_end THEN x.valid_from END DESC,
                 x.valid_from, x.created_at DESC
        LIMIT 1
    ) a ON TRUE
    LEFT JOIN LATERAL (
        -- The first move recorded of those after the period end says which department it left, which
        -- is the one held on that day; a move recorded since for a day up to it has dated the day itself.
        -- shortcut: events recorded before from_org_unit_id existed, and org-chart
        -- rebinds that write no event, fall back to today's department; upgrade when
        -- department history is queryable.
        SELECT CASE WHEN max(m.recorded_at) FILTER (WHERE m.moved_on <= r.period_end)
                       > min(m.recorded_at) FILTER (WHERE m.moved_on > r.period_end)
                    THEN (array_agg(m.to_org_unit_id ORDER BY m.moved_on DESC, m.recorded_at DESC)
                          FILTER (WHERE m.moved_on <= r.period_end))[1]
                    ELSE (array_agg(m.from_org_unit_id ORDER BY m.recorded_at, m.moved_on)
                          FILTER (WHERE m.moved_on > r.period_end))[1] END AS org_unit_id
        FROM (
            SELECT"#, console_platform_db::act_day!("h"), r#"AS moved_on,
                   COALESCE(h.applied_at, h.created_at) AS recorded_at,
                   h.from_org_unit_id, h.to_org_unit_id
            FROM employee_lifecycle_events h
            WHERE h.org_id = e.org_id AND h.employee_id = e.id
              AND h.state = 'APPLIED' AND h.event_type <> 'RESCIND'
              AND h.to_org_unit_id IS NOT NULL AND h.to_org_unit_id IS DISTINCT FROM h.from_org_unit_id
              AND NOT EXISTS (
                  SELECT 1 FROM employee_lifecycle_events v
                  WHERE v.org_id = h.org_id AND v.voids_event_id = h.id AND v.state = 'APPLIED'
              )
            OFFSET 0 -- each day is worked out once
        ) m
    ) mv ON TRUE
    LEFT JOIN LATERAL (
        -- The legal entity's own record is the one source of its name; no imported label is
        -- evidence. A name put right later was wrong in the period too, so the last one on
        -- record counts, up to the first change of name from a day after the period.
        SELECT x.name FROM (
            SELECT n.name, n.effective_from, n.version,
                   bool_or(n.effective_from > r.period_end AND n.name <> n.name_before
                           AND n.reason_code NOT IN ('CORRECTION', 'CERT_ERROR_CORRECTION'))
                       OVER (ORDER BY n.effective_from, n.version) AS renamed
            FROM (
                SELECT v.name, v.effective_from, v.version, v.reason_code,
                       lag(v.name) OVER (ORDER BY v.effective_from, v.version) AS name_before
                FROM legal_entity_revisions v
                WHERE v.org_id = e.org_id AND v.legal_entity_id = a.legal_entity_id
            ) n
        ) x
        WHERE x.renamed IS NOT TRUE
        ORDER BY x.effective_from DESC, x.version DESC
        LIMIT 1
    ) entity ON TRUE
    WHERE dl.org_id = $1 AND dl.run_id = $2"#) };
}

/// One UPDATE over a run's lines. The placement is the assignment in force at the
/// period end, or the last one held before it, so a leaver keeps the legal entity
/// and workplace they left from; a pay-group run looks only at its own legal
/// entity. A line never placed keeps the company it was written with; a placed
/// line names its legal entity.
const PLACE_LINES_SQL: &str = concat!(
    r#"
UPDATE payroll_draft_lines l
   SET legal_entity_id = p.legal_entity_id, workplace_id = p.workplace_id,
       org_unit_id = p.org_unit_id, employee_company = p.company, updated_at = now()
  FROM ("#,
    placement_rows!("payroll_draft_lines"),
    r#") p
 WHERE l.id = p.id AND ($3::uuid[] IS NULL OR l.id = ANY($3))
   AND (l.legal_entity_id, l.workplace_id, l.org_unit_id, l.employee_company)
       IS DISTINCT FROM (p.legal_entity_id, p.workplace_id, p.org_unit_id, p.company)
"#
);

/// Places the run's lines, or `only` those named.
pub(crate) async fn place_lines_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
    only: Option<&[Uuid]>,
) -> Result<(), sqlx::Error> {
    sqlx::query(PLACE_LINES_SQL)
        .bind(org_id)
        .bind(run_id)
        .bind(only)
        .execute(tx.as_mut())
        .await?;
    Ok(())
}
