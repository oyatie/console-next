-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Link immutable evidence revisions within the same engagement.
-- contract-of: 0174
SET LOCAL lock_timeout = '2s';

ALTER TABLE consulting_diagnostics
    ADD COLUMN supersedes_id UUID,
    ADD COLUMN correction_reason TEXT,
    ADD UNIQUE (id, engagement_id),
    ADD UNIQUE (supersedes_id),
    ADD FOREIGN KEY (supersedes_id, engagement_id) REFERENCES consulting_diagnostics(id, engagement_id),
    ADD CHECK (id IS DISTINCT FROM supersedes_id),
    ADD CHECK ((supersedes_id IS NULL AND correction_reason IS NULL) OR
               (supersedes_id IS NOT NULL AND correction_reason IS NOT NULL AND char_length(btrim(correction_reason)) BETWEEN 1 AND 1000));

ALTER TABLE consulting_findings
    ADD COLUMN supersedes_id UUID,
    ADD COLUMN correction_reason TEXT,
    ADD UNIQUE (id, engagement_id),
    ADD UNIQUE (supersedes_id),
    ADD FOREIGN KEY (supersedes_id, engagement_id) REFERENCES consulting_findings(id, engagement_id),
    ADD CHECK (id IS DISTINCT FROM supersedes_id),
    ADD CHECK ((supersedes_id IS NULL AND correction_reason IS NULL) OR
               (supersedes_id IS NOT NULL AND correction_reason IS NOT NULL AND char_length(btrim(correction_reason)) BETWEEN 1 AND 1000));

CREATE TRIGGER trg_consulting_diagnostics_zz_append_only BEFORE UPDATE OR DELETE ON consulting_diagnostics
    FOR EACH ROW EXECUTE FUNCTION governance_append_only_record();

CREATE TRIGGER trg_consulting_findings_zz_append_only BEFORE UPDATE OR DELETE ON consulting_findings
    FOR EACH ROW EXECUTE FUNCTION governance_append_only_record();
COMMENT ON COLUMN consulting_diagnostics.supersedes_id IS 'pd:none — predecessor evidence row identifier';
COMMENT ON COLUMN consulting_diagnostics.correction_reason IS 'pd:personal — reviewer-entered correction reason may identify people';
COMMENT ON COLUMN consulting_findings.supersedes_id IS 'pd:none — predecessor evidence row identifier';
COMMENT ON COLUMN consulting_findings.correction_reason IS 'pd:personal — reviewer-entered correction reason may identify people';
