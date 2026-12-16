-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — a workplace's opening also counts the placements recorded during setup, which the running binary reads at once; it only ever moves an opening earlier, never later.
-- During setup an opening date nobody entered no longer holds a person's placement.
-- A workplace or legal entity saved in setup without an opening date starts its record on the day
-- it was saved (the add sheet sent that day for a blank opening date), so an import placed
-- everyone from that day and noted every row, and a hand placement or move before it was refused.
-- Now:
--   - entity_workplace_admits_from is the first day a placement may start there: the opening after
--     go-live; during setup only an opening a person entered (an opening, incorporation or business
--     start date) binds it, never a draft's placeholder or the day the record was saved;
--   - entity_workplace_opens_on also counts the earliest live placement recorded during setup
--     (before go-live), so a workplace never has people before it opens, and a rolled-back import
--     takes that opening back with it;
--   - entity_workplace_opened_on_basis tells the workplace screen what its opening date rests on.
-- shortcut: an opening date a person typed as the very day the record was saved reads as not
-- entered; a column recording who gave the date would tell them apart, worth adding if that case
-- is ever reported.
-- Rollback: restore the preceding entity_workplace_opens_on, then drop entity_workplace_opened_on_basis,
-- entity_workplace_admits_from, entity_workplace_entered_opening, entity_legal_entity_opens_on and the
-- two indexes. No stored data changes.
SET LOCAL lock_timeout = '2s';

-- The earliest placement at a workplace or under a legal entity, read by the opening: the causes a
-- placement recorded during setup carries (a hire then is SETUP_BIND; HIRE and data-migration rows
-- are not setup placements).
CREATE INDEX employment_assignments_setup_workplace_idx
    ON employment_assignments (org_id, workplace_id, valid_from)
    WHERE (cause IN ('SETUP_BIND', 'TRANSFER', 'GROUP_TRANSFER', 'CORRECTION'));
CREATE INDEX employment_assignments_setup_entity_idx
    ON employment_assignments (org_id, legal_entity_id, valid_from)
    WHERE (cause IN ('SETUP_BIND', 'TRANSFER', 'GROUP_TRANSFER', 'CORRECTION'));

-- A legal entity's opening on its own records, as known at known_at: its first record, or its
-- incorporation date when one was entered, else its business registration's start, if earlier.
CREATE FUNCTION entity_legal_entity_opens_on(tenant UUID, legal_entity UUID, known_at TIMESTAMPTZ) RETURNS DATE
LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT CASE WHEN bool_or(r.incorporated_on IS NOT NULL) THEN LEAST(min(r.effective_from), min(r.incorporated_on))
        ELSE LEAST(min(r.effective_from),
            (SELECT min(c.effective_from) FROM business_registrations b
             JOIN business_registration_revisions c ON c.org_id = b.org_id AND c.registration_id = b.id
             WHERE b.org_id = tenant AND b.legal_entity_id = legal_entity AND b.voided_at IS NULL
               AND (known_at IS NULL OR c.created_at <= known_at))) END
    FROM legal_entity_revisions r
    WHERE r.org_id = tenant AND r.legal_entity_id = legal_entity AND (known_at IS NULL OR r.created_at <= known_at)
$$;

-- A placement counts from when it was recorded until it is superseded (a rollback, a moved hire
-- date); with no known_at, only live ones. Recorded during setup: before go-live, or while the
-- tenant is still in setup.
CREATE OR REPLACE FUNCTION entity_workplace_opens_on(workplace UUID, known_at TIMESTAMPTZ DEFAULT NULL) RETURNS DATE
LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT GREATEST(
        LEAST(
            (SELECT min(r.effective_from) FROM workplace_revisions r
             WHERE r.org_id = w.org_id AND r.workplace_id = w.id AND (known_at IS NULL OR r.created_at <= known_at)),
            (SELECT min(a.valid_from) FROM employment_assignments a
             WHERE a.org_id = w.org_id AND a.workplace_id = w.id AND a.cause IN ('SETUP_BIND', 'TRANSFER', 'GROUP_TRANSFER', 'CORRECTION')
               AND a.created_at < s.until AND (known_at IS NULL OR a.created_at <= known_at)
               AND (a.superseded_at IS NULL OR a.superseded_at > known_at))),
        LEAST(
            entity_legal_entity_opens_on(w.org_id, w.legal_entity_id, known_at),
            (SELECT min(a.valid_from) FROM employment_assignments a
             WHERE a.org_id = w.org_id AND a.legal_entity_id = w.legal_entity_id AND a.cause IN ('SETUP_BIND', 'TRANSFER', 'GROUP_TRANSFER', 'CORRECTION')
               AND a.created_at < s.until AND (known_at IS NULL OR a.created_at <= known_at)
               AND (a.superseded_at IS NULL OR a.superseded_at > known_at)))
    ) FROM workplaces w
    CROSS JOIN LATERAL (SELECT (SELECT COALESCE(p.go_live_at, CASE WHEN p.phase = 'SETUP' THEN 'infinity'::timestamptz END)
                                FROM tenant_phase p WHERE p.org_id = w.org_id) AS until) s
    WHERE w.id = workplace
$$;

-- The opening date a person entered for the workplace: its latest opening date (a correction may
-- set one before its first record), else its first record. None for a draft's placeholder or for the
-- day the record was saved, which the add sheet sent for a blank one.
CREATE FUNCTION entity_workplace_entered_opening(workplace UUID) RETURNS DATE
LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT CASE WHEN NOT w.needs_confirmation THEN NULLIF(
        (SELECT COALESCE((array_agg(r.opened_on ORDER BY r.version DESC))[1], min(r.effective_from))
         FROM workplace_revisions r WHERE r.org_id = w.org_id AND r.workplace_id = w.id),
        (w.created_at AT TIME ZONE 'Asia/Seoul')::date) END
    FROM workplaces w WHERE w.id = workplace
$$;

CREATE FUNCTION entity_workplace_admits_from(workplace UUID) RETURNS DATE
LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT CASE WHEN NOT EXISTS (SELECT 1 FROM tenant_phase p WHERE p.org_id = w.org_id AND p.phase = 'SETUP')
        THEN entity_workplace_opens_on(w.id)
        ELSE GREATEST(
            entity_workplace_entered_opening(w.id),
            CASE WHEN NOT e.needs_confirmation THEN NULLIF(
                entity_legal_entity_opens_on(e.org_id, e.id, NULL),
                (e.created_at AT TIME ZONE 'Asia/Seoul')::date) END)
        END
    FROM workplaces w JOIN legal_entities e ON e.org_id = w.org_id AND e.id = w.legal_entity_id
    WHERE w.id = workplace
$$;

-- What the workplace's opening date rests on: ENTERED (the date on record; always after go-live),
-- EARLIEST_PLACEMENT (during setup nobody entered one and its earliest placement opens it) or
-- NOT_ENTERED (during setup nobody entered one and nobody is placed before the date on record).
CREATE FUNCTION entity_workplace_opened_on_basis(workplace UUID) RETURNS TEXT
LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT CASE
        WHEN p.phase IS DISTINCT FROM 'SETUP' OR entity_workplace_entered_opening(w.id) IS NOT NULL THEN 'ENTERED'
        WHEN EXISTS (SELECT 1 FROM employment_assignments a
                     WHERE a.org_id = w.org_id AND a.workplace_id = w.id AND a.cause IN ('SETUP_BIND', 'TRANSFER', 'GROUP_TRANSFER', 'CORRECTION')
                       AND a.superseded_at IS NULL AND a.valid_from = entity_workplace_opens_on(w.id))
            THEN 'EARLIEST_PLACEMENT'
        ELSE 'NOT_ENTERED' END
    FROM workplaces w LEFT JOIN tenant_phase p ON p.org_id = w.org_id
    WHERE w.id = workplace
$$;

REVOKE ALL ON FUNCTION entity_legal_entity_opens_on(UUID, UUID, TIMESTAMPTZ), entity_workplace_entered_opening(UUID),
    entity_workplace_admits_from(UUID), entity_workplace_opened_on_basis(UUID) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION entity_legal_entity_opens_on(UUID, UUID, TIMESTAMPTZ), entity_workplace_entered_opening(UUID),
    entity_workplace_admits_from(UUID), entity_workplace_opened_on_basis(UUID) TO console_rt;
