-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — a second check beside the old one that accepts and refuses the same snapshots, so the running release writes as before.
-- contract-of: 0333
SET LOCAL lock_timeout = '2s';

-- A snapshot names about 160 setting versions, and the old check ran its pattern once for each: four fifths of what
-- writing an audit row cost. Here the pattern reads all texts in one pass. A quote, a backslash or a line break inside
-- a text is escaped in the array's text, so no text can pass for two.
-- No migration reads the rows already there, however many they are: 0333 made the old check read every row of its
-- time, each row since was written under it, and both checks accept the same. Marking this one as passed by every
-- row is left to a later migration; it holds for each new row from now on.
ALTER TABLE audit_events ADD CONSTRAINT audit_events_decision_snapshot_versions_check CHECK (
    jsonb_typeof(decision_snapshot) = 'object'
    AND NOT jsonb_path_exists(decision_snapshot, '$.* ? (@.type() != "number" && @.type() != "string")')
    AND NOT jsonb_path_exists(decision_snapshot, '$.* ? (@.type() == "number" && @ < 0)')
    AND jsonb_path_query_array(decision_snapshot, '$.* ? (@.type() == "string")')::text
        ~ '^\[(?:"(?:[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}|sha256:[0-9a-f]{64})"(?:, )?)*\]$'
) NOT VALID;
