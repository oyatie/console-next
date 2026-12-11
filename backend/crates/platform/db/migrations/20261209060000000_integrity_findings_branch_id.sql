-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — Add optional branch_id soft-reference scoping column and index to governance_findings.
SET LOCAL lock_timeout = '2s';

ALTER TABLE governance_findings
    ADD COLUMN branch_id UUID NULL;

COMMENT ON COLUMN governance_findings.branch_id IS
    'pd:none — optional branch scope soft reference of the flagged record (NULL for tenant-wide findings)';

CREATE INDEX idx_governance_findings_org_branch_status
    ON governance_findings (org_id, branch_id, status, detected_at DESC)
    WHERE (branch_id IS NOT NULL);
