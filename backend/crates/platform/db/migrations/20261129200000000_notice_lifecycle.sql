-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Link corrected publications to their original notice and preserve terminal decisions.
-- contract-of: 0162
SET LOCAL lock_timeout = '2s';

ALTER TABLE notices
    ADD COLUMN predecessor_id UUID,
    ADD COLUMN terminal_status TEXT,
    ADD COLUMN terminal_reason TEXT,
    ADD COLUMN correction_reason TEXT,
    ADD CONSTRAINT notices_predecessor_tenant_fk FOREIGN KEY (predecessor_id, org_id)
        REFERENCES notices(id, org_id) ON DELETE RESTRICT,
    ADD CONSTRAINT notices_successor_unique UNIQUE (predecessor_id),
    ADD CONSTRAINT notices_terminal_shape CHECK (
        (terminal_status IS NULL AND terminal_reason IS NULL)
        OR (terminal_reason IS NOT NULL AND char_length(btrim(terminal_reason)) BETWEEN 1 AND 1000
            AND terminal_status IS NOT NULL AND (
                (status = 'draft' AND terminal_status = 'discarded')
                OR (status = 'published' AND terminal_status IN ('withdrawn','superseded'))))),
    ADD CONSTRAINT notices_correction_shape CHECK (
        (predecessor_id IS NULL AND correction_reason IS NULL)
        OR (predecessor_id IS NOT NULL AND predecessor_id <> id AND status = 'published'
            AND correction_reason IS NOT NULL AND char_length(btrim(correction_reason)) BETWEEN 1 AND 1000));

COMMENT ON COLUMN notices.predecessor_id IS 'pd:none — preceding publication in the correction chain';
COMMENT ON COLUMN notices.terminal_status IS 'pd:none — withdrawal, supersession, or draft discard';
COMMENT ON COLUMN notices.terminal_reason IS 'pd:personal — reviewer-entered terminal decision reason';
COMMENT ON COLUMN notices.correction_reason IS 'pd:personal — reviewer-entered reason for this corrected publication';
