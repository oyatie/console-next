-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — a setup identifier correction may be recorded without evidence; after go-live every correction still carries it.
-- contract-of: 0264
-- Owner rule: setup asks no reason and no evidence. The ledger keeps the correction (history shows it) with a null
-- document_id, allowed only when change_mode is SETUP; a governed or sole-holder correction still needs its document.
--
-- Rollback rehearsal (an older release on this schema): its readers never decode document_id from this table except the
-- correction register, which joins on exception_id, and a SETUP row has none (entity_identifier_corrections_governed),
-- so a null never reaches it. History reads field, values, reason, mode and actor. An older writer always sends a
-- document, so it satisfies the new CHECK.
SET LOCAL lock_timeout = '2s';
ALTER TABLE entity_identifier_corrections
    ALTER COLUMN document_id DROP NOT NULL,
    ADD CONSTRAINT entity_identifier_corrections_evidence
        CHECK (document_id IS NOT NULL OR change_mode = 'SETUP') NOT VALID;
ALTER TABLE entity_identifier_corrections
    VALIDATE CONSTRAINT entity_identifier_corrections_evidence;
COMMENT ON COLUMN entity_identifier_corrections.document_id IS
    'pd:none — the evidence kept (the registry extract or the registration certificate); NULL only for a SETUP correction made without one';
