-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — a workplace opens on the opening date typed for it, also while other facts of it are missing; the running binary reads both functions at once and they only ever move an opening earlier or name one that was typed.
-- contract-of: 20261217020400000
-- An opening date typed for a workplace that still awaits confirmation was stored, yet read as not entered: the screen
-- showed none, and a hire or a team dated from it was refused. And one typed after the workplace was saved, earlier than
-- the day it was saved, did not open it earlier. Both functions keep their signatures and everything else they do.
-- Rollback: restore both functions as 20261217020400000 created them. No stored data changes.
SET LOCAL lock_timeout = '2s';

-- The opening as known at known_at: the first record or the opening date typed last, whichever is earlier, or the earliest
-- placement recorded during setup; never before its legal entity.
CREATE OR REPLACE FUNCTION entity_workplace_opens_on(workplace UUID, known_at TIMESTAMPTZ DEFAULT NULL) RETURNS DATE
LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT GREATEST(
        LEAST(
            (SELECT LEAST(min(r.effective_from), (array_agg(r.opened_on ORDER BY r.version DESC))[1]) FROM workplace_revisions r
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

-- The opening date a person typed. None while nobody did: a draft without one, or a workplace saved during setup whose
-- opening is the day it was saved (see 20261217020400000).
CREATE OR REPLACE FUNCTION entity_workplace_entered_opening(workplace UUID) RETURNS DATE
LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT CASE
        WHEN w.needs_confirmation AND o.typed IS NULL THEN NULL
        WHEN o.opened = (w.created_at AT TIME ZONE 'Asia/Seoul')::date
             AND w.created_at < (SELECT COALESCE(p.go_live_at, CASE WHEN p.phase = 'SETUP' THEN 'infinity'::timestamptz END)
                                 FROM tenant_phase p WHERE p.org_id = w.org_id) THEN NULL
        ELSE o.opened END
    FROM workplaces w
    CROSS JOIN LATERAL (SELECT (array_agg(r.opened_on ORDER BY r.version DESC))[1] AS typed, min(r.effective_from) AS first
                        FROM workplace_revisions r WHERE r.org_id = w.org_id AND r.workplace_id = w.id) r
    CROSS JOIN LATERAL (SELECT r.typed, COALESCE(r.typed, r.first) AS opened) o
    WHERE w.id = workplace
$$;
