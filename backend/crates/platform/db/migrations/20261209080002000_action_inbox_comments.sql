-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- Comments attached to action inbox items with author FK, idempotency, and redaction support.
SET LOCAL lock_timeout = '2s';

CREATE TABLE action_inbox_comments (
    id              UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    org_id          UUID        NOT NULL REFERENCES organizations (id) ON DELETE RESTRICT,
    item_id         TEXT        NOT NULL
        CONSTRAINT action_inbox_comments_item_id_shape CHECK (char_length(item_id) BETWEEN 3 AND 200),
    author_id       UUID        NOT NULL,
    body            TEXT        NOT NULL
        CONSTRAINT action_inbox_comments_body_shape CHECK (btrim(body) <> '' AND char_length(body) <= 2000),
    idempotency_key TEXT        NULL
        CONSTRAINT action_inbox_comments_idem_shape CHECK (
            idempotency_key IS NULL OR (btrim(idempotency_key) = idempotency_key AND char_length(idempotency_key) BETWEEN 1 AND 128)
        ),
    redacted_at     TIMESTAMPTZ NULL,
    redacted_by     UUID        NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (org_id, item_id, author_id, idempotency_key),
    FOREIGN KEY (author_id, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (redacted_by, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT
);

CREATE INDEX idx_action_inbox_comments_org_item
    ON action_inbox_comments (org_id, item_id, created_at ASC, id ASC);

ALTER TABLE action_inbox_comments ENABLE ROW LEVEL SECURITY;
ALTER TABLE action_inbox_comments FORCE ROW LEVEL SECURITY;

CREATE POLICY org_isolation ON action_inbox_comments
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);

REVOKE ALL ON TABLE action_inbox_comments FROM PUBLIC, console_rt;
GRANT SELECT, INSERT, UPDATE ON TABLE action_inbox_comments TO console_rt;

COMMENT ON TABLE action_inbox_comments IS 'Comments attached to action inbox items within a tenant';
COMMENT ON COLUMN action_inbox_comments.id IS 'pd:none — primary key of the inbox comment';
COMMENT ON COLUMN action_inbox_comments.org_id IS 'pd:none — tenant organization id';
COMMENT ON COLUMN action_inbox_comments.item_id IS 'pd:personal — action inbox item identifier the comment belongs to';
COMMENT ON COLUMN action_inbox_comments.author_id IS 'pd:personal — account that authored this comment';
COMMENT ON COLUMN action_inbox_comments.body IS 'pd:personal — free-text comment body written by the author (or redaction marker)';
COMMENT ON COLUMN action_inbox_comments.idempotency_key IS 'pd:none — optional caller idempotency key deduplicating comment submission retries';
COMMENT ON COLUMN action_inbox_comments.redacted_at IS 'pd:none — timestamp when the comment body was redacted or erased';
COMMENT ON COLUMN action_inbox_comments.redacted_by IS 'pd:personal — account that redacted or erased this comment';
COMMENT ON COLUMN action_inbox_comments.created_at IS 'pd:none — timestamp when the comment was created';
