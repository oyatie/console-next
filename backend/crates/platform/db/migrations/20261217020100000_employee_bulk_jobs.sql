-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
--
-- Rollback rehearsal (an older release on this schema): its binary never reads or writes these tables, so it runs as
-- before; a job this release queued waits, untouched, until a binary that knows its act drives it again.
-- Rollback: DROP TABLE employee_bulk_job_items; DROP TABLE employee_bulk_jobs.
SET LOCAL lock_timeout = '2s';

-- A bulk act on people (a setup registration cancel, and later acts) as a background job. One request names everyone,
-- by id or by a roster filter resolved and frozen at submit; the server works through them in batches of its own
-- size, each batch one transaction that writes the people's changes and their outcome rows together, so a crash
-- rolls back both and a resumed job applies each person once. Separate from employee_lifecycle_bulk_jobs on purpose:
-- that table's stale-job pass in a running older binary would finish these rows as interrupted.
CREATE TABLE employee_bulk_jobs (
    org_id              UUID        NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    id                  UUID        NOT NULL DEFAULT gen_random_uuid(),
    act                 TEXT        NOT NULL CHECK (act ~ '^[a-z][a-z_]{0,39}$'),
    idempotency_key     TEXT        NOT NULL CHECK (char_length(idempotency_key) BETWEEN 16 AND 200),
    request_fingerprint TEXT        NOT NULL CHECK (request_fingerprint ~ '^[0-9a-f]{64}$'),
    params              JSONB       NOT NULL CHECK (jsonb_typeof(params) = 'object'),
    requested_by        UUID        NOT NULL,
    principal           JSONB       NOT NULL,
    authority           TEXT        NOT NULL,
    state               TEXT        NOT NULL DEFAULT 'queued'
        CHECK (state IN ('queued', 'running', 'stopping', 'stopped', 'cancelled', 'done', 'failed')),
    total               INTEGER     NOT NULL CHECK (total > 0),
    done                INTEGER     NOT NULL DEFAULT 0 CHECK (done >= 0),
    refused             INTEGER     NOT NULL DEFAULT 0 CHECK (refused >= 0),
    failed              INTEGER     NOT NULL DEFAULT 0 CHECK (failed >= 0),
    error               JSONB       NULL,
    failed_steps        INTEGER     NOT NULL DEFAULT 0 CHECK (failed_steps >= 0),
    stopped_by          UUID        NULL,
    heartbeat_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    started_at          TIMESTAMPTZ NULL,
    finished_at         TIMESTAMPTZ NULL,
    PRIMARY KEY (org_id, id),
    UNIQUE (org_id, requested_by, idempotency_key),
    FOREIGN KEY (requested_by, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT,
    CHECK (done + refused + failed <= total),
    CHECK ((state IN ('stopped', 'cancelled', 'done', 'failed')) = (finished_at IS NOT NULL)),
    CHECK ((state = 'failed') = (error IS NOT NULL)),
    -- One job of an act runs per tenant at a time; the others wait queued.
    CONSTRAINT employee_bulk_jobs_one_running EXCLUDE USING btree (org_id WITH =, act WITH =)
        WHERE (state IN ('running', 'stopping'))
);
CREATE INDEX employee_bulk_jobs_open ON employee_bulk_jobs (org_id, act, created_at)
    WHERE state IN ('queued', 'running', 'stopping');
CREATE INDEX employee_bulk_jobs_mine ON employee_bulk_jobs (org_id, requested_by, created_at DESC);
ALTER TABLE employee_bulk_jobs ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_bulk_jobs FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON employee_bulk_jobs
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);
REVOKE ALL ON employee_bulk_jobs FROM PUBLIC, console_rt;
GRANT SELECT, INSERT, UPDATE ON employee_bulk_jobs TO console_rt;
COMMENT ON TABLE employee_bulk_jobs IS 'Bulk acts on people run as background jobs: who asked, what, how far it got and how it ended.';
COMMENT ON COLUMN employee_bulk_jobs.org_id IS 'pd:none — tenant scope';
COMMENT ON COLUMN employee_bulk_jobs.id IS 'pd:none — job id';
COMMENT ON COLUMN employee_bulk_jobs.act IS 'pd:none — the act every person in the job receives, such as setup_delete';
COMMENT ON COLUMN employee_bulk_jobs.idempotency_key IS 'pd:none — the submit request''s Idempotency-Key, unique per submitter';
COMMENT ON COLUMN employee_bulk_jobs.request_fingerprint IS 'pd:none — SHA-256 of the act and the submit request body';
COMMENT ON COLUMN employee_bulk_jobs.params IS 'pd:personal — what the act applies to each person (a date, a reason, a note)';
COMMENT ON COLUMN employee_bulk_jobs.requested_by IS 'pd:personal — user who submitted the job';
COMMENT ON COLUMN employee_bulk_jobs.principal IS 'pd:personal — the account and grants the job acts with, so a restarted worker resumes it as its submitter';
COMMENT ON COLUMN employee_bulk_jobs.authority IS 'pd:none — the submitter''s subject version and session generation at submit; a change stops the job';
COMMENT ON COLUMN employee_bulk_jobs.state IS 'pd:none — queued, running, stopping, stopped, cancelled, done or failed';
COMMENT ON COLUMN employee_bulk_jobs.total IS 'pd:none — people in the job';
COMMENT ON COLUMN employee_bulk_jobs.done IS 'pd:none — people the act was applied to';
COMMENT ON COLUMN employee_bulk_jobs.refused IS 'pd:none — people the act refused';
COMMENT ON COLUMN employee_bulk_jobs.failed IS 'pd:none — people the server failed on';
COMMENT ON COLUMN employee_bulk_jobs.error IS 'pd:none — the code and fixed message a failed job stopped on';
COMMENT ON COLUMN employee_bulk_jobs.failed_steps IS 'pd:none — driver steps in a row that failed outside any one person; past a bound the job fails';
COMMENT ON COLUMN employee_bulk_jobs.stopped_by IS 'pd:personal — user who asked the job to stop';
COMMENT ON COLUMN employee_bulk_jobs.heartbeat_at IS 'pd:none — the last batch a driver finished';
COMMENT ON COLUMN employee_bulk_jobs.created_at IS 'pd:none — submitted at';
COMMENT ON COLUMN employee_bulk_jobs.started_at IS 'pd:none — the first batch began at';
COMMENT ON COLUMN employee_bulk_jobs.finished_at IS 'pd:none — ended at';

-- Everyone a job names, frozen at submit, and each person's outcome, written in the transaction that applied it.
CREATE TABLE employee_bulk_job_items (
    org_id       UUID        NOT NULL,
    job_id       UUID        NOT NULL,
    employee_id  UUID        NOT NULL,
    state        TEXT        NOT NULL DEFAULT 'pending' CHECK (state IN ('pending', 'done', 'refused', 'failed')),
    code         TEXT        NULL CHECK (code ~ '^[a-z][a-z0-9_]{0,79}$'),
    message      TEXT        NULL CHECK (char_length(message) <= 500),
    attempts     INTEGER     NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    processed_at TIMESTAMPTZ NULL,
    tried_at     TIMESTAMPTZ NULL,
    PRIMARY KEY (org_id, job_id, employee_id),
    FOREIGN KEY (org_id, job_id) REFERENCES employee_bulk_jobs (org_id, id) ON DELETE CASCADE,
    CHECK ((state = 'pending') = (processed_at IS NULL)),
    CHECK ((state IN ('refused', 'failed')) = (code IS NOT NULL))
);
CREATE INDEX employee_bulk_job_items_pending ON employee_bulk_job_items (org_id, job_id, attempts, employee_id)
    WHERE (state = 'pending');
ALTER TABLE employee_bulk_job_items ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_bulk_job_items FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON employee_bulk_job_items
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);
REVOKE ALL ON employee_bulk_job_items FROM PUBLIC, console_rt;
GRANT SELECT, INSERT, UPDATE ON employee_bulk_job_items TO console_rt;
COMMENT ON TABLE employee_bulk_job_items IS 'The people a bulk job names and the outcome for each.';
COMMENT ON COLUMN employee_bulk_job_items.org_id IS 'pd:none — tenant scope';
COMMENT ON COLUMN employee_bulk_job_items.job_id IS 'pd:none — the job';
COMMENT ON COLUMN employee_bulk_job_items.employee_id IS 'pd:personal — the person the act is applied to';
COMMENT ON COLUMN employee_bulk_job_items.state IS 'pd:none — pending, done, refused or failed';
COMMENT ON COLUMN employee_bulk_job_items.code IS 'pd:none — the refusal or failure code';
COMMENT ON COLUMN employee_bulk_job_items.message IS 'pd:none — the server''s fixed English message for the code';
COMMENT ON COLUMN employee_bulk_job_items.attempts IS 'pd:none — times the server failed on this person; retried until the third';
COMMENT ON COLUMN employee_bulk_job_items.processed_at IS 'pd:none — when the outcome was recorded';
COMMENT ON COLUMN employee_bulk_job_items.tried_at IS 'pd:none — when the server last failed on this pending person; their next try waits';
