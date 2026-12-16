-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
--
-- Rollback rehearsal (an older release on this schema): its binary never reads or writes setup_resets nor calls
-- setup_resetting(), so it runs as before; a reset it did not start cannot be queued by it.
-- Rollback: DROP FUNCTION setup_reset_release_numbers(); DROP FUNCTION setup_resetting(); DROP TABLE setup_resets.
SET LOCAL lock_timeout = '2s';

-- Start over during setup: one job per request takes the tenant back to an empty setup (every applied import
-- rolled back, every person's registration cancelled, every legal entity, workplace and department voided, the
-- import's remembered columns and values forgotten), keeping the tenant, its accounts, grants and terms. While a
-- job is queued, setup writes are refused; the job's own transaction names itself in app.setup_reset_job.
CREATE TABLE setup_resets (
    org_id       UUID        NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    id           UUID        NOT NULL DEFAULT gen_random_uuid(),
    state        TEXT        NOT NULL CHECK (state IN ('queued', 'done', 'failed')),
    counts       JSONB       NOT NULL CHECK (jsonb_typeof(counts) = 'object'),
    progress     JSONB       NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(progress) = 'object'),
    error        JSONB       NULL,
    requested_by UUID        NOT NULL,
    principal    JSONB       NOT NULL,
    requested_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at  TIMESTAMPTZ NULL CHECK ((state = 'queued') = (finished_at IS NULL)),
    PRIMARY KEY (org_id, id),
    FOREIGN KEY (requested_by, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT,
    -- One job queued per tenant at a time.
    CONSTRAINT setup_resets_one_queued EXCLUDE USING btree (org_id WITH =) WHERE (state = 'queued')
);
CREATE INDEX setup_resets_latest ON setup_resets (org_id, requested_at DESC);
ALTER TABLE setup_resets ENABLE ROW LEVEL SECURITY;
ALTER TABLE setup_resets FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON setup_resets
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);
REVOKE ALL ON setup_resets FROM PUBLIC, console_rt;
GRANT SELECT, INSERT, UPDATE ON setup_resets TO console_rt;
COMMENT ON TABLE setup_resets IS 'Start-over jobs of a tenant in setup: what each removes, how far it got and how it ended.';
COMMENT ON COLUMN setup_resets.org_id IS 'pd:none — tenant scope';
COMMENT ON COLUMN setup_resets.id IS 'pd:none — job id';
COMMENT ON COLUMN setup_resets.state IS 'pd:none — queued (running or waiting), done or failed';
COMMENT ON COLUMN setup_resets.counts IS 'pd:none — counts the request showed: runs, people, legal entities, workplaces, departments';
COMMENT ON COLUMN setup_resets.progress IS 'pd:none — counts done so far';
COMMENT ON COLUMN setup_resets.error IS 'pd:none — the refusal code and status a failed job stopped on';
COMMENT ON COLUMN setup_resets.requested_by IS 'pd:personal — user who started it';
COMMENT ON COLUMN setup_resets.principal IS 'pd:personal — the account and grants the job acts with, so a restarted worker resumes it as its requester';
COMMENT ON COLUMN setup_resets.requested_at IS 'pd:none — when it was started';
COMMENT ON COLUMN setup_resets.finished_at IS 'pd:none — when it ended';

-- Whether the armed tenant is starting over, seen from any transaction but the job's own.
CREATE FUNCTION setup_resetting() RETURNS BOOLEAN
LANGUAGE sql STABLE SET search_path = public, pg_temp AS $$
    SELECT EXISTS (
        SELECT 1 FROM setup_resets r
         WHERE r.org_id = NULLIF(current_setting('app.current_org', true), '')::uuid
           AND r.state = 'queued'
           AND r.id::text IS DISTINCT FROM NULLIF(current_setting('app.setup_reset_job', true), ''));
$$;
REVOKE ALL ON FUNCTION setup_resetting() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION setup_resetting() TO console_rt;

-- Start over frees the employee numbers its rolled-back imports left on their voided records (a setup rollback keeps
-- them taken), as a setup delete frees its own, so the same roster takes the same numbers again. Setup only.
CREATE FUNCTION setup_reset_release_numbers() RETURNS INTEGER
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    v_org UUID := NULLIF(current_setting('app.current_org', true), '')::uuid;
    v_released INTEGER;
BEGIN
    IF v_org IS NULL OR NOT EXISTS (SELECT 1 FROM tenant_phase WHERE org_id = v_org AND phase = 'SETUP') THEN
        RAISE EXCEPTION 'employee numbers are released only while the tenant sets up';
    END IF;
    PERFORM set_config('app.include_voided', 'on', true);
    UPDATE employees SET employee_number = NULL, source_key = 'voided:' || id::text, updated_at = now()
     WHERE org_id = v_org AND employment_status = 'VOIDED' AND pii_destroyed_at IS NOT NULL
       AND employee_number IS NOT NULL;
    GET DIAGNOSTICS v_released = ROW_COUNT;
    PERFORM set_config('app.include_voided', 'off', true);
    RETURN v_released;
END $$;
REVOKE ALL ON FUNCTION setup_reset_release_numbers() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION setup_reset_release_numbers() TO console_rt;
