-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — A planned change that was taken back leaves every read; no row has been taken back before this release.
-- The history opens the policy for its own statement. The release before reads no such row, so nothing it plans for returns.
SET LOCAL lock_timeout = '2s';

CREATE POLICY hide_withdrawn ON legal_entity_revisions AS RESTRICTIVE
    USING (withdrawn_at IS NULL OR current_setting('app.include_withdrawn', true) = 'on');
CREATE POLICY hide_withdrawn ON business_registration_revisions AS RESTRICTIVE
    USING (withdrawn_at IS NULL OR current_setting('app.include_withdrawn', true) = 'on');
CREATE POLICY hide_withdrawn ON workplace_revisions AS RESTRICTIVE
    USING (withdrawn_at IS NULL OR current_setting('app.include_withdrawn', true) = 'on');
