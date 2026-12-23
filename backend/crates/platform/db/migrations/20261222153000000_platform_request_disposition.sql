-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- No default and no history rewrite. Existing replies and old writers leave
-- this empty. A decision is an immutable part of the vendor's response.
ALTER TABLE platform_request_events ADD COLUMN disposition TEXT
    CHECK (disposition IS NULL OR (
        vendor AND category='FEATURE' AND action IN ('REPLY','RESOLVE')
        AND disposition IN ('IN_REVIEW','PLANNED','DELIVERED','NOT_PLANNED')
    ));
COMMENT ON COLUMN platform_request_events.disposition IS 'pd:none -- explicit product decision on a vendor response to a feature request';
