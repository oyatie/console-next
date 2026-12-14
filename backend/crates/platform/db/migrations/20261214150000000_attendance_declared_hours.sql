-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — widen the entry kind check so a day can be recorded as hours without clock times.
-- contract-of: 0358
-- A DECLARED entry keeps worked minutes as entered, in buckets by the flags each minute
-- carries (overtime, night, holiday; a minute counts once whatever its flags), beside the
-- break and the minutes late, left early and stepped out, and no segments. Only non-zero
-- keys are stored. The work schedule classifies the buckets on every read, as it does
-- clock times. One day holds at most 24 hours worked.
-- Rollback: the column and the wider check stay. A binary from before this release fails on
-- every DECLARED row it reads, current or not: entries are append-only, so a void or a
-- correction adds a row beside it and the person's month history still reads the DECLARED
-- one. Voiding is therefore no remedy. Rolling back is safe only while no DECLARED row exists,
-- that is while the attendance-declared-hours toggle has never been switched on (check that
-- SELECT 1 FROM attendance_entries WHERE kind = 'DECLARED' LIMIT 1 finds nothing); once one
-- exists, fix forward.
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
        AND declared - ARRAY['plain', 'night', 'overtime', 'overtime_night', 'holiday', 'holiday_night', 'holiday_overtime', 'holiday_overtime_night', 'break', 'late', 'early', 'away'] = '{}'::jsonb
        AND NOT jsonb_path_exists(declared, 'strict $.* ? (@.type() != "number" || @ < 1 || @ > 1440 || @ != @.floor())')
        AND COALESCE((declared->>'plain')::numeric, 0)
            + COALESCE((declared->>'night')::numeric, 0)
            + COALESCE((declared->>'overtime')::numeric, 0)
            + COALESCE((declared->>'overtime_night')::numeric, 0)
            + COALESCE((declared->>'holiday')::numeric, 0)
            + COALESCE((declared->>'holiday_night')::numeric, 0)
            + COALESCE((declared->>'holiday_overtime')::numeric, 0)
            + COALESCE((declared->>'holiday_overtime_night')::numeric, 0)
            BETWEEN 1 AND 1440
    ))
) NOT VALID;
ALTER TABLE attendance_entries VALIDATE CONSTRAINT attendance_entries_declared_check;

COMMENT ON COLUMN attendance_entries.kind IS 'pd:personal — TIMES | CLOCK_IN_ONLY | ABSENT | OUTSIDE_WORK | BUSINESS_TRIP | DECLARED | VOID';
COMMENT ON COLUMN attendance_entries.declared IS 'pd:personal — hours recorded without clock times: worked minutes by overtime, night and holiday flags, the break, and minutes late, early and away, as entered';
