-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — append immutable staff classification and comment correction evidence.
-- Rollback: disable revision endpoints; original tickets, notes and retained revisions remain readable.
SET LOCAL lock_timeout = '2s';

-- console-gate: audited-table support_ticket_classifications
CREATE TABLE support_ticket_classifications (
    org_id uuid NOT NULL REFERENCES organizations(id),
    ticket_id uuid NOT NULL REFERENCES support_tickets(id),
    revision bigint NOT NULL CHECK (revision > 0),
    actor_id uuid NOT NULL REFERENCES users(id),
    occurred_at timestamptz NOT NULL,
    reason text NOT NULL CHECK (char_length(btrim(reason)) BETWEEN 1 AND 1000),
    old_category text NOT NULL,
    new_category text NOT NULL,
    old_priority text NOT NULL,
    new_priority text NOT NULL,
    old_due_at timestamptz,
    new_due_at timestamptz,
    PRIMARY KEY (org_id,ticket_id,revision)
);
ALTER TABLE support_ticket_classifications ENABLE ROW LEVEL SECURITY;
ALTER TABLE support_ticket_classifications FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON support_ticket_classifications
    USING (org_id=NULLIF(current_setting('app.current_org',true),'')::uuid)
    WITH CHECK (org_id=NULLIF(current_setting('app.current_org',true),'')::uuid AND EXISTS (SELECT 1 FROM support_tickets t WHERE t.org_id=support_ticket_classifications.org_id AND t.id=support_ticket_classifications.ticket_id));
REVOKE ALL ON support_ticket_classifications FROM PUBLIC,console_rt;
GRANT SELECT, INSERT ON support_ticket_classifications TO console_rt;
COMMENT ON COLUMN support_ticket_classifications.org_id IS 'pd:none — tenant boundary';
COMMENT ON COLUMN support_ticket_classifications.ticket_id IS 'pd:none — original ticket';
COMMENT ON COLUMN support_ticket_classifications.revision IS 'pd:none — classification version';
COMMENT ON COLUMN support_ticket_classifications.actor_id IS 'pd:personal — reviewing staff account';
COMMENT ON COLUMN support_ticket_classifications.occurred_at IS 'pd:none — decision time';
COMMENT ON COLUMN support_ticket_classifications.reason IS 'pd:personal — reviewer reason';
COMMENT ON COLUMN support_ticket_classifications.old_category IS 'pd:none — previous category';
COMMENT ON COLUMN support_ticket_classifications.new_category IS 'pd:none — revised category';
COMMENT ON COLUMN support_ticket_classifications.old_priority IS 'pd:none — previous priority';
COMMENT ON COLUMN support_ticket_classifications.new_priority IS 'pd:none — revised priority';
COMMENT ON COLUMN support_ticket_classifications.old_due_at IS 'pd:none — original service deadline';
COMMENT ON COLUMN support_ticket_classifications.new_due_at IS 'pd:none — revised service deadline';

-- console-gate: audited-table support_comment_corrections
CREATE TABLE support_comment_corrections (
    org_id uuid NOT NULL REFERENCES organizations(id),
    ticket_id uuid NOT NULL REFERENCES support_tickets(id),
    comment_id uuid NOT NULL REFERENCES support_ticket_comments(id),
    revision bigint NOT NULL CHECK (revision > 0),
    actor_id uuid NOT NULL REFERENCES users(id),
    occurred_at timestamptz NOT NULL,
    reason text NOT NULL CHECK (char_length(btrim(reason)) BETWEEN 1 AND 1000),
    body text NOT NULL CHECK (char_length(btrim(body)) BETWEEN 1 AND 8000),
    PRIMARY KEY (org_id,comment_id,revision)
);
ALTER TABLE support_comment_corrections ENABLE ROW LEVEL SECURITY;
ALTER TABLE support_comment_corrections FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON support_comment_corrections
    USING (org_id=NULLIF(current_setting('app.current_org',true),'')::uuid)
    WITH CHECK (org_id=NULLIF(current_setting('app.current_org',true),'')::uuid AND EXISTS (SELECT 1 FROM support_tickets t WHERE t.org_id=support_comment_corrections.org_id AND t.id=support_comment_corrections.ticket_id) AND EXISTS (SELECT 1 FROM support_ticket_comments c WHERE c.org_id=support_comment_corrections.org_id AND c.ticket_id=support_comment_corrections.ticket_id AND c.id=support_comment_corrections.comment_id));
REVOKE ALL ON support_comment_corrections FROM PUBLIC,console_rt;
GRANT SELECT, INSERT ON support_comment_corrections TO console_rt;
CREATE INDEX support_comment_corrections_by_ticket ON support_comment_corrections(org_id,ticket_id,occurred_at,comment_id,revision);
COMMENT ON COLUMN support_comment_corrections.org_id IS 'pd:none — tenant boundary';
COMMENT ON COLUMN support_comment_corrections.ticket_id IS 'pd:none — original ticket';
COMMENT ON COLUMN support_comment_corrections.comment_id IS 'pd:none — original comment';
COMMENT ON COLUMN support_comment_corrections.revision IS 'pd:none — comment version';
COMMENT ON COLUMN support_comment_corrections.actor_id IS 'pd:personal — author account';
COMMENT ON COLUMN support_comment_corrections.occurred_at IS 'pd:none — correction time';
COMMENT ON COLUMN support_comment_corrections.reason IS 'pd:personal — author correction reason';
COMMENT ON COLUMN support_comment_corrections.body IS 'pd:personal — corrected comment text';
