-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Capture filing facts and archive prior evidence when a workplace closure changes.
-- contract-of: 0257
-- migration-backfill: Populate the new checklist for establishments already closed at deployment.
SET LOCAL lock_timeout = '2s';

CREATE TABLE workplace_closure_filings (
    org_id uuid NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    workplace_id uuid NOT NULL,
    closed_on date NOT NULL,
    kind text NOT NULL CHECK (kind IN ('NTS_CLOSE','NTS_AMEND','NTS_REVIEW','NPS','NHIS','EI','IACI')),
    source_record_id uuid NOT NULL,
    owner_user_id uuid,
    confirmed_due_on date,
    resolution text CHECK (resolution IN ('FILED','NOT_REQUIRED')),
    evidence_reference text CHECK (char_length(btrim(evidence_reference)) BETWEEN 1 AND 200),
    resolved_by uuid,
    resolved_at timestamptz,
    withdrawn_at timestamptz,
    version integer NOT NULL DEFAULT 1 CHECK (version > 0),
    PRIMARY KEY (org_id,id),
    FOREIGN KEY (org_id, workplace_id) REFERENCES workplaces(org_id,id),
    FOREIGN KEY (owner_user_id, org_id) REFERENCES users(id,org_id),
    FOREIGN KEY (resolved_by, org_id) REFERENCES users(id,org_id),
    CHECK ((resolution IS NULL) = (resolved_at IS NULL)
       AND (resolution IS NULL) = (resolved_by IS NULL)
       AND (resolution IS NULL) = (evidence_reference IS NULL))
);
CREATE UNIQUE INDEX workplace_closure_filings_active ON workplace_closure_filings(org_id,workplace_id,kind)
    WHERE withdrawn_at IS NULL;
CREATE INDEX workplace_closure_filings_history ON workplace_closure_filings(org_id,workplace_id,closed_on);
ALTER TABLE workplace_closure_filings ENABLE ROW LEVEL SECURITY;
ALTER TABLE workplace_closure_filings FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON workplace_closure_filings
    USING (org_id = NULLIF(current_setting('app.current_org', true),'')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true),'')::uuid);
REVOKE ALL ON workplace_closure_filings FROM PUBLIC,console_rt;
GRANT SELECT, INSERT ON workplace_closure_filings TO console_rt;
GRANT UPDATE (owner_user_id,confirmed_due_on,resolution,evidence_reference,resolved_by,resolved_at,withdrawn_at,version)
    ON workplace_closure_filings TO console_rt;

COMMENT ON TABLE workplace_closure_filings IS 'Registration facts captured at the closure transition, retained across corrections and reopenings';
COMMENT ON COLUMN workplace_closure_filings.org_id IS 'pd:none — tenant';
COMMENT ON COLUMN workplace_closure_filings.id IS 'pd:none — checklist entry';
COMMENT ON COLUMN workplace_closure_filings.workplace_id IS 'pd:none — closed establishment';
COMMENT ON COLUMN workplace_closure_filings.closed_on IS 'pd:none — closure effective date';
COMMENT ON COLUMN workplace_closure_filings.kind IS 'pd:none — registration-specific obligation or applicability review';
COMMENT ON COLUMN workplace_closure_filings.source_record_id IS 'pd:none — tax registration, insurance revision or unresolved workplace';
COMMENT ON COLUMN workplace_closure_filings.owner_user_id IS 'pd:personal — responsible user, or entity management for unattributed historical closures';
COMMENT ON COLUMN workplace_closure_filings.confirmed_due_on IS 'pd:none — deadline confirmed for this registration by its operator';
COMMENT ON COLUMN workplace_closure_filings.resolution IS 'pd:none — filed or a documented applicability decision';
COMMENT ON COLUMN workplace_closure_filings.evidence_reference IS 'pd:personal — agency receipt or applicability decision reference';
COMMENT ON COLUMN workplace_closure_filings.resolved_by IS 'pd:personal — operator recording evidence';
COMMENT ON COLUMN workplace_closure_filings.resolved_at IS 'pd:none — resolution recording time';
COMMENT ON COLUMN workplace_closure_filings.withdrawn_at IS 'pd:none — closure reopened or corrected';
COMMENT ON COLUMN workplace_closure_filings.version IS 'pd:none — concurrency token';

-- The runtime may archive a completed entry when the closure changes. Its original
-- resolution, reference and attribution survive any subsequent command.
CREATE FUNCTION workplace_closure_filing_guard() RETURNS trigger LANGUAGE plpgsql
SET search_path = pg_catalog AS $$
BEGIN
    IF OLD.withdrawn_at IS NOT NULL OR NEW.version <> OLD.version+1
       OR ((OLD.resolution IS NOT NULL OR NEW.withdrawn_at IS NOT NULL) AND
           (NEW.withdrawn_at IS NULL OR
           (NEW.owner_user_id,NEW.confirmed_due_on,NEW.resolution,NEW.evidence_reference,NEW.resolved_by,NEW.resolved_at)
           IS DISTINCT FROM
           (OLD.owner_user_id,OLD.confirmed_due_on,OLD.resolution,OLD.evidence_reference,OLD.resolved_by,OLD.resolved_at))) THEN
        RAISE EXCEPTION 'closed filing evidence is immutable' USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION workplace_closure_filing_guard() FROM PUBLIC;
CREATE TRIGGER trg_workplace_closure_filing_guard BEFORE UPDATE ON workplace_closure_filings
    FOR EACH ROW EXECUTE FUNCTION workplace_closure_filing_guard();

-- Both backfill and the close transaction use this scope-limited projection. Reconstruct the
-- tax link before the first later change when a closure is backdated.
CREATE FUNCTION workplace_closure_facts(p_org uuid, p_workplace uuid, p_on date, p_previous_on date DEFAULT NULL)
RETURNS TABLE(kind text, source_record_id uuid) LANGUAGE sql STABLE SECURITY INVOKER SET search_path = pg_catalog, public AS $$
    WITH link AS (
        SELECT w.id, w.org_id,
               CASE WHEN c.id IS NULL THEN w.registration_id ELSE c.from_registration_id END AS reg,
               CASE WHEN c.id IS NULL THEN w.sub_serial ELSE c.from_sub_serial END AS serial,
               CASE WHEN c.id IS NULL THEN w.not_registered_reason_code ELSE c.from_not_registered_reason_code END AS reason
          FROM workplaces w LEFT JOIN LATERAL (
             SELECT c.* FROM workplace_registration_changes c WHERE c.org_id=w.org_id AND c.workplace_id=w.id
                AND c.effective_from>p_on ORDER BY c.effective_from,c.created_at,c.id LIMIT 1
          ) c ON true WHERE w.org_id=p_org AND w.id=p_workplace
    ), tax AS (
        SELECT CASE
            WHEN l.reg IS NULL AND l.reason IS NULL THEN 'NTS_REVIEW'
            WHEN r.id IS NULL THEN NULL
            WHEN r.brn IS NULL OR r.holder_workplace_id IS NULL THEN 'NTS_REVIEW'
            WHEN r.holder_workplace_id=l.id THEN 'NTS_CLOSE'
            WHEN l.serial IS NOT NULL AND rr.unit_taxation IS TRUE THEN 'NTS_AMEND'
            WHEN l.serial IS NOT NULL THEN 'NTS_REVIEW'
        END AS kind, COALESCE(l.reg,l.id) AS source_record_id
        FROM link l LEFT JOIN business_registrations r ON r.org_id=l.org_id AND r.id=l.reg
             AND r.voided_at IS NULL AND (r.closed_on IS NULL OR r.closed_on>=p_on OR r.closed_on=p_previous_on)
        LEFT JOIN LATERAL (
             SELECT br.unit_taxation FROM business_registration_revisions br
             WHERE br.org_id=l.org_id AND br.registration_id=r.id AND br.effective_from<=p_on
             ORDER BY br.effective_from DESC,br.version DESC LIMIT 1
        ) rr ON true
    ), insurance AS (
        SELECT DISTINCT ON (i.insurer) i.insurer,i.id,i.status,i.unit_mode
          FROM workplace_insurance_revisions i WHERE i.org_id=p_org AND i.workplace_id=p_workplace
           AND i.effective_from<=p_on ORDER BY i.insurer,i.effective_from DESC,i.version DESC
    )
    SELECT t.kind,t.source_record_id FROM tax t WHERE t.kind IS NOT NULL
    UNION ALL SELECT i.insurer,i.id FROM insurance i
        WHERE i.status IN ('ESTABLISHED','ESTABLISHED_NUMBER_PENDING') AND i.unit_mode='OWN'
$$;
REVOKE ALL ON FUNCTION workplace_closure_facts(uuid,uuid,date,date) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION workplace_closure_facts(uuid,uuid,date,date) TO console_rt;

CREATE FUNCTION workplace_refresh_closure_filings() RETURNS trigger LANGUAGE plpgsql SECURITY INVOKER
SET search_path = pg_catalog, public AS $$
BEGIN
    IF TG_OP='UPDATE' THEN
        IF OLD.closed_on IS NOT DISTINCT FROM NEW.closed_on THEN RETURN NEW; END IF;
        UPDATE workplace_closure_filings SET withdrawn_at=now(),version=version+1
          WHERE org_id=NEW.org_id AND workplace_id=NEW.id AND withdrawn_at IS NULL;
    END IF;
    IF NEW.closed_on IS NOT NULL THEN
        INSERT INTO workplace_closure_filings(org_id,workplace_id,closed_on,kind,source_record_id,owner_user_id)
        SELECT NEW.org_id,NEW.id,NEW.closed_on,f.kind,f.source_record_id,
               (SELECT r.actor_id FROM workplace_revisions r WHERE r.org_id=NEW.org_id AND r.workplace_id=NEW.id
                    AND r.status='CLOSED' ORDER BY r.version DESC LIMIT 1)
          FROM workplace_closure_facts(NEW.org_id,NEW.id,NEW.closed_on,CASE WHEN TG_OP='UPDATE' THEN OLD.closed_on END) f;
    END IF;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION workplace_refresh_closure_filings() FROM PUBLIC;
CREATE TRIGGER trg_workplace_closure_filings AFTER INSERT OR UPDATE OF closed_on ON workplaces
    FOR EACH ROW EXECUTE FUNCTION workplace_refresh_closure_filings();

-- Migrations also run as a non-bypass owner against forced RLS.
DO $$
DECLARE
    tenant uuid;
    previous_org text := current_setting('app.current_org', true);
BEGIN
    FOR tenant IN SELECT id FROM platform_list_organizations() LOOP
        PERFORM set_config('app.current_org',tenant::text,true);
        INSERT INTO workplace_closure_filings(org_id,workplace_id,closed_on,kind,source_record_id,owner_user_id)
        SELECT w.org_id,w.id,w.closed_on,f.kind,f.source_record_id,r.actor_id
        FROM workplaces w CROSS JOIN LATERAL workplace_closure_facts(w.org_id,w.id,w.closed_on) f
        LEFT JOIN LATERAL (SELECT r.actor_id FROM workplace_revisions r WHERE r.org_id=w.org_id
            AND r.workplace_id=w.id AND r.status='CLOSED' ORDER BY r.version DESC LIMIT 1) r ON true
        WHERE w.org_id=tenant AND w.closed_on IS NOT NULL AND w.voided_at IS NULL
        ON CONFLICT (org_id,workplace_id,kind) WHERE withdrawn_at IS NULL DO NOTHING;
    END LOOP;
    PERFORM set_config('app.current_org',coalesce(previous_org,''),true);
END $$;

INSERT INTO realtime_topic_map(target_type,action,resource_type,carries_id)
VALUES ('workplace','workplace.closure_filing','workplace',true) ON CONFLICT DO NOTHING;
