-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Preserve each draft ballot while making revised options selectable only in the current revision.
-- contract-of: 0073
SET LOCAL lock_timeout = '2s';

ALTER TABLE collaboration_polls ADD COLUMN option_revision integer NOT NULL DEFAULT 1 CHECK (option_revision > 0);
ALTER TABLE collaboration_poll_options ADD COLUMN revision integer NOT NULL DEFAULT 1 CHECK (revision > 0);
COMMENT ON COLUMN collaboration_polls.option_revision IS 'pd:none — active immutable ballot revision';
COMMENT ON COLUMN collaboration_poll_options.revision IS 'pd:none — immutable ballot revision';
ALTER TABLE collaboration_poll_options
    ADD UNIQUE (poll_id, revision, position),
    DROP CONSTRAINT collaboration_poll_options_poll_id_position_key;
