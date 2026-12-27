-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- The minutes the clock times of an entry leave out themselves: the length of a break typed
-- after them, or the sum of the gaps between their spans. A read then takes the break as it was
-- taken in place of the planned one. NULL: the times say nothing of a break, or the entry was
-- saved before this column; both read as before, so no stored day changes by itself.
-- A length typed after a single span is stored beside the span as typed. Zero is a break worked
-- through.
-- Rollback: the column stays. A binary from before this release ignores it: it takes the
-- planned break out of the times, and on a day without a schedule it counts them whole.
SET LOCAL lock_timeout = '2s';

-- Every existing row is NULL, so the check holds without rewriting the table.
ALTER TABLE attendance_entries ADD COLUMN gap_minutes SMALLINT
    CHECK (gap_minutes IS NULL OR (gap_minutes BETWEEN 0 AND 2880 AND kind = 'TIMES'));

COMMENT ON COLUMN attendance_entries.gap_minutes IS 'pd:personal — minutes the clock times leave out themselves: a break typed after them, or the gaps between their spans; NULL when they say nothing of a break or were saved before this was kept';
