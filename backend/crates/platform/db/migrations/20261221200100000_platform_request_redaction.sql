-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- The requester or a vendor operator can remove a conversation's text. The receipts, the
-- order and the audit trail stay; only the text becomes the fixed tombstone, and only the
-- three columns below may change after an event is written.
ALTER TABLE platform_request_events ADD COLUMN redacted_at TIMESTAMPTZ
    CHECK (redacted_at IS NULL OR (message = '[redacted]'));
ALTER TABLE platform_request_events ADD COLUMN redacted_by UUID;
GRANT UPDATE (message, redacted_at, redacted_by) ON platform_request_events TO console_rt;
COMMENT ON COLUMN platform_request_events.redacted_at IS 'pd:none -- time the conversation text was removed';
COMMENT ON COLUMN platform_request_events.redacted_by IS 'pd:personal -- account that removed the conversation text';
