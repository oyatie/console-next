-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

ALTER TABLE org_change_requests
    ADD COLUMN schedule_attempt_count INTEGER NOT NULL DEFAULT 0;
ALTER TABLE org_change_requests
    ADD COLUMN schedule_next_attempt_at TIMESTAMPTZ;

COMMENT ON COLUMN org_change_requests.schedule_attempt_count IS
    'pd:none — consecutive failed scheduled-apply attempts for exponential backoff';
COMMENT ON COLUMN org_change_requests.schedule_next_attempt_at IS
    'pd:none — earliest timestamp when the scheduler may retry a refused scheduled change';

CREATE INDEX idx_org_change_requests_due
    ON org_change_requests (org_id, effective_date, created_at)
    WHERE (status = 'APPROVED');
