-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- What happens to the access given on a department a change closes: chosen with the change, carried out when it closes.
-- The release before does not read this table: after going back to it, chosen moves are not carried out.
SET LOCAL lock_timeout = '2s';

CREATE TABLE org_change_access_moves (
    org_id            UUID        NOT NULL REFERENCES organizations (id) ON DELETE RESTRICT,
    request_id        UUID        NOT NULL,
    grant_id          UUID        NOT NULL,
    to_kind           TEXT        NULL CHECK (to_kind IN ('LEGAL_ENTITY', 'WORKPLACE', 'DEPARTMENT')),
    to_node_id        UUID        NULL,
    chosen_by         UUID        NULL,
    chosen_at         TIMESTAMPTZ NULL,
    authorized        BOOLEAN     NOT NULL DEFAULT false,
    seen_valid_to     TIMESTAMPTZ NULL,
    seen_role_version INTEGER     NULL,
    seen_path         UUID[]      NULL,
    new_grant_id      UUID        NULL,
    activates_at      TIMESTAMPTZ NULL,
    outcome           TEXT        NULL CHECK (outcome IN ('ENDED', 'MOVED', 'NOT_MOVED')),
    outcome_code      TEXT        NULL CHECK (outcome_code ~ '^[a-z][a-z0-9_]{2,63}$'),
    settled_at        TIMESTAMPTZ NULL,
    PRIMARY KEY (org_id, request_id, grant_id),
    FOREIGN KEY (request_id, org_id) REFERENCES org_change_requests (id, org_id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, grant_id) REFERENCES access_grants (org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (chosen_by, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT,
    CONSTRAINT org_change_access_moves_destination CHECK ((to_kind IS NULL) = (to_node_id IS NULL)),
    CONSTRAINT org_change_access_moves_choice CHECK ((chosen_by IS NULL) = (chosen_at IS NULL) AND (chosen_by IS NOT NULL OR outcome IS NOT NULL)),
    CONSTRAINT org_change_access_moves_settled CHECK ((outcome IS NULL) = (settled_at IS NULL))
);
CREATE INDEX org_change_access_moves_open_idx ON org_change_access_moves (org_id, request_id) WHERE outcome = 'NOT_MOVED';

ALTER TABLE org_change_access_moves ENABLE ROW LEVEL SECURITY;
ALTER TABLE org_change_access_moves FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON org_change_access_moves
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);
REVOKE ALL ON TABLE org_change_access_moves FROM PUBLIC, console_rt;
GRANT SELECT, INSERT, UPDATE ON TABLE org_change_access_moves TO console_rt;

COMMENT ON TABLE org_change_access_moves IS 'What becomes of each access grant on a department an organization change closes';
COMMENT ON COLUMN org_change_access_moves.org_id IS 'pd:none — tenant organization id';
COMMENT ON COLUMN org_change_access_moves.request_id IS 'pd:none — the organization change that closes the department';
COMMENT ON COLUMN org_change_access_moves.grant_id IS 'pd:none — the grant on that department';
COMMENT ON COLUMN org_change_access_moves.to_kind IS 'pd:none — kind of the place the access moves to; NULL when it ends';
COMMENT ON COLUMN org_change_access_moves.to_node_id IS 'pd:none — the place the access moves to; NULL when it ends';
COMMENT ON COLUMN org_change_access_moves.chosen_by IS 'pd:personal — account that chose; NULL when nobody did before the department closed';
COMMENT ON COLUMN org_change_access_moves.chosen_at IS 'pd:none — when the choice was made';
COMMENT ON COLUMN org_change_access_moves.authorized IS 'pd:none — the chooser could manage this access at both places when choosing';
COMMENT ON COLUMN org_change_access_moves.seen_valid_to IS 'pd:none — end of the grant when it was chosen';
COMMENT ON COLUMN org_change_access_moves.seen_role_version IS 'pd:none — version of the granted role when it was chosen';
COMMENT ON COLUMN org_change_access_moves.seen_path IS 'pd:none — the chosen place and those above it when it was chosen';
COMMENT ON COLUMN org_change_access_moves.new_grant_id IS 'pd:none — the grant made, or to be made, at the chosen place';
COMMENT ON COLUMN org_change_access_moves.activates_at IS 'pd:none — when strong access moved here takes effect, as announced at the choice; NULL when nothing waits';
COMMENT ON COLUMN org_change_access_moves.outcome IS 'pd:none — ENDED, MOVED or NOT_MOVED once the department closed; NOT_MOVED waits for a decision';
COMMENT ON COLUMN org_change_access_moves.outcome_code IS 'pd:none — why the access ended or did not move';
COMMENT ON COLUMN org_change_access_moves.settled_at IS 'pd:none — when the outcome was recorded';
