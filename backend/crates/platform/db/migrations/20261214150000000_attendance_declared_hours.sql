-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — widen the entry kind check so a day can be recorded as hours without clock times.
-- contract-of: 0358
-- A DECLARED entry keeps the minutes as typed, {work, overtime, holiday, night}, and no
-- segments; the work schedule classifies them on every read, as it does clock times.
-- Night is the share of the hours worked at night, never more hours. An entry is either
-- holiday hours or plain hours, and one day holds at most 24 hours.
-- Rollback: the column and the wider check stay. A binary from before this release reads a
-- DECLARED entry as corrupt, so keep the release toggle that gates their writes off, or void
-- declared entries, before rolling back.
SET LOCAL lock_timeout = '2s';

ALTER TABLE attendance_entries ADD COLUMN declared JSONB;
ALTER TABLE attendance_entries DROP CONSTRAINT attendance_entries_kind_check;
ALTER TABLE attendance_entries ADD CONSTRAINT attendance_entries_kind_check
    CHECK (kind IN ('TIMES', 'CLOCK_IN_ONLY', 'ABSENT', 'OUTSIDE_WORK', 'BUSINESS_TRIP', 'DECLARED', 'VOID')) NOT VALID;
ALTER TABLE attendance_entries VALIDATE CONSTRAINT attendance_entries_kind_check;
ALTER TABLE attendance_entries ADD CONSTRAINT attendance_entries_declared_check CHECK (
    (kind = 'DECLARED') = (declared IS NOT NULL)
    AND (declared IS NULL OR (
        jsonb_typeof(declared) = 'object'
        AND declared ?& ARRAY['work', 'overtime', 'holiday', 'night']
        AND declared - ARRAY['work', 'overtime', 'holiday', 'night'] = '{}'::jsonb
        AND jsonb_typeof(declared->'work') = 'number'
        AND jsonb_typeof(declared->'overtime') = 'number'
        AND jsonb_typeof(declared->'holiday') = 'number'
        AND jsonb_typeof(declared->'night') = 'number'
        AND (declared->>'work')::numeric = trunc((declared->>'work')::numeric)
        AND (declared->>'overtime')::numeric = trunc((declared->>'overtime')::numeric)
        AND (declared->>'holiday')::numeric = trunc((declared->>'holiday')::numeric)
        AND (declared->>'night')::numeric = trunc((declared->>'night')::numeric)
        AND (declared->>'work')::numeric >= 0
        AND (declared->>'overtime')::numeric >= 0
        AND (declared->>'holiday')::numeric >= 0
        AND (declared->>'night')::numeric >= 0
        AND ((declared->>'work')::numeric = 0 OR (declared->>'holiday')::numeric = 0)
        AND (declared->>'work')::numeric + (declared->>'overtime')::numeric + (declared->>'holiday')::numeric
            BETWEEN 1 AND 1440
        AND (declared->>'night')::numeric
            <= (declared->>'work')::numeric + (declared->>'overtime')::numeric + (declared->>'holiday')::numeric
    ))
) NOT VALID;
ALTER TABLE attendance_entries VALIDATE CONSTRAINT attendance_entries_declared_check;

COMMENT ON COLUMN attendance_entries.kind IS 'pd:personal — TIMES | CLOCK_IN_ONLY | ABSENT | OUTSIDE_WORK | BUSINESS_TRIP | DECLARED | VOID';
COMMENT ON COLUMN attendance_entries.declared IS 'pd:personal — hours recorded without clock times: work, overtime, holiday and night minutes as typed';
