-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Add optional branch_id scoping column, validated FK, and index to governance_findings.
-- contract-of: 0050
SET LOCAL lock_timeout = '2s';

ALTER TABLE governance_findings
    ADD COLUMN branch_id UUID NULL;

COMMENT ON COLUMN governance_findings.branch_id IS
    'pd:none — optional branch scope of the flagged record (NULL for tenant-wide findings)';

ALTER TABLE governance_findings
    ADD CONSTRAINT governance_findings_branch_fk
    FOREIGN KEY (branch_id, org_id) REFERENCES branches (id, org_id)
    ON DELETE SET NULL NOT VALID;

ALTER TABLE governance_findings
    VALIDATE CONSTRAINT governance_findings_branch_fk;

CREATE INDEX idx_governance_findings_org_branch_status
    ON governance_findings (org_id, branch_id, status, detected_at DESC)
    WHERE branch_id IS NOT NULL;
