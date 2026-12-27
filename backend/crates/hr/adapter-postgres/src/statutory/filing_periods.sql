-- SPDX-License-Identifier: LicenseRef-Proprietary
-- Resolve version boundaries once for ranking, birthday checks and detail hydration.
WITH source_bounds AS (
    SELECT min(first_on) AS first_on, max(last_on) AS last_on
    FROM (
        SELECT effective_date::date - (event_type = 'GROUP_TRANSFER')::int AS first_on,
               effective_date::date AS last_on
        FROM employee_lifecycle_events WHERE org_id = $1
        UNION ALL
        SELECT exit_on, exit_on FROM unnest($2::date[]) exit_on
        UNION ALL
        SELECT anchor_on, anchor_on FROM insurance_filing_requests
        WHERE org_id = $1 AND filing_kind <> 'ACQUIRE_REQUESTED'
        UNION ALL
        -- An unreported acquisition files under its person's corrected hire date; any other
        -- person's hire date is their opening event's, already bounded above.
        SELECT entity_try_iso_date(hire_date), entity_try_iso_date(hire_date)
        FROM employees WHERE org_id = $1 AND id IN (
            SELECT employee_id FROM employee_corrections WHERE org_id = $1 AND field = 'hire_date'
        )
    ) sources
), versions AS MATERIALIZED (
    SELECT code, effective_from, effective_to_exclusive, filing_rule,
           recording_held, requires_workplace_change, trigger_event_kinds,
           filing_rule->>'filing_kind' AS filing_kind, filing_rule->>'insurer' AS insurer,
           COALESCE((filing_rule->>'loss_offset_days')::int, 0) AS loss_days,
           filing_rule->>'age_trigger_years' IS NOT NULL AS is_age
    -- A draft rule (not released, or its applicability unverified) is not yet a filing anyone must make.
    FROM lifecycle_filing_rules WHERE filing_rule IS NOT NULL AND recording_held IS NOT TRUE
), in_bounds AS MATERIALIZED (
    -- Asked before the losses are paired: every loss version against every other costs more than all the rest.
    SELECT v.* FROM versions v CROSS JOIN source_bounds
    WHERE is_age OR (effective_from <= last_on AND (effective_to_exclusive IS NULL OR first_on < effective_to_exclusive))
), periods AS (
    SELECT r.*, r.effective_from AS event_from, r.effective_to_exclusive AS event_until
    FROM in_bounds r WHERE filing_kind <> 'LOSE'
    UNION ALL
    -- The loss offset is selected at exit. The duty can be a later version
    -- when the offset crosses a cutover.
    SELECT r.*, greatest(base.effective_from, r.effective_from - base.loss_days),
           least(base.effective_to_exclusive, r.effective_to_exclusive - base.loss_days)
    FROM versions r JOIN in_bounds base USING (filing_kind, insurer)
    WHERE r.filing_kind = 'LOSE' AND daterange(base.effective_from, base.effective_to_exclusive)
        && daterange(r.effective_from - base.loss_days, r.effective_to_exclusive - base.loss_days)
)
SELECT jsonb_agg(jsonb_build_object(
           'event_from', event_from, 'event_until', event_until, 'filing_kind', filing_kind,
           'insurer', insurer, 'is_age', is_age,
           'recording_held', recording_held, 'requires_workplace_change', requires_workplace_change,
           'trigger_event_kinds', trigger_event_kinds
       )) AS periods, filing_rule, min(event_from) AS first_possible_on,
       (SELECT min((COALESCE(p.go_live_at, now()) AT TIME ZONE z.time_zone)::date)
        FROM (SELECT $1::uuid AS id) tenant LEFT JOIN tenant_phase p ON p.org_id=tenant.id
        CROSS JOIN LATERAL (SELECT time_zone FROM lifecycle_country_packs WHERE is_default
            UNION SELECT time_zone FROM workplaces WHERE org_id=tenant.id
            UNION SELECT time_zone FROM legal_entities WHERE org_id=tenant.id) z) AS go_live_on
FROM periods CROSS JOIN source_bounds
WHERE is_age
   OR (event_from <= last_on AND (event_until IS NULL OR first_on < event_until))
GROUP BY code, effective_from, filing_rule
