-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — a legal entity opens on the opening date typed last for its business registration, also when it was typed after the registration was saved; the running binary reads the function at once and it only ever moves an opening earlier.
-- contract-of: 20261217020400000
-- A registration saved without its opening date starts on the day it was saved. The date typed later was stored, but the
-- legal entity still opened on the day of saving, so after go-live nobody could be placed before the first person's day.
-- The function keeps its signature and everything else it does; its workplaces' openings read it.
-- Rollback: restore the function as 20261217020400000 created it. No stored data changes.
SET LOCAL lock_timeout = '2s';

CREATE OR REPLACE FUNCTION entity_legal_entity_opens_on(tenant UUID, legal_entity UUID, known_at TIMESTAMPTZ) RETURNS DATE
LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT CASE WHEN bool_or(r.incorporated_on IS NOT NULL) THEN LEAST(min(r.effective_from), min(r.incorporated_on))
        ELSE LEAST(min(r.effective_from),
            (SELECT min(o.opened) FROM business_registrations b
             CROSS JOIN LATERAL (SELECT LEAST(min(c.effective_from), (array_agg(c.opened_on ORDER BY c.version DESC))[1]) AS opened
                                 FROM business_registration_revisions c
                                 WHERE c.org_id = b.org_id AND c.registration_id = b.id
                                   AND (known_at IS NULL OR c.created_at <= known_at)) o
             WHERE b.org_id = tenant AND b.legal_entity_id = legal_entity AND b.voided_at IS NULL)) END
    FROM legal_entity_revisions r
    WHERE r.org_id = tenant AND r.legal_entity_id = legal_entity AND (known_at IS NULL OR r.created_at <= known_at)
$$;
