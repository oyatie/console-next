-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — Exact hours (minutes) and days (six decimals) on payroll lines beside the two-decimal columns.
SET LOCAL lock_timeout = '2s';

-- The NUMERIC(10,2) hour and day columns round on write: a 0.125-day balance is
-- stored as 0.13. These keep what the source stated. The old columns stay
-- written for the previous release's readers; a NULL here is a row that
-- release wrote, and readers fall back to the old column.
ALTER TABLE payroll_draft_lines ADD COLUMN work_days_exact NUMERIC(16,6) NULL CHECK (work_days_exact IS NULL OR (work_days_exact >= 0));
ALTER TABLE payroll_draft_lines ADD COLUMN paid_holiday_days_exact NUMERIC(16,6) NULL CHECK (paid_holiday_days_exact IS NULL OR (paid_holiday_days_exact >= 0));
ALTER TABLE payroll_draft_lines ADD COLUMN regular_minutes BIGINT NULL CHECK (regular_minutes IS NULL OR (regular_minutes >= 0));
ALTER TABLE payroll_draft_lines ADD COLUMN overtime_minutes BIGINT NULL CHECK (overtime_minutes IS NULL OR (overtime_minutes >= 0));
ALTER TABLE payroll_draft_lines ADD COLUMN night_minutes BIGINT NULL CHECK (night_minutes IS NULL OR (night_minutes >= 0));
ALTER TABLE payroll_draft_lines ADD COLUMN holiday_minutes BIGINT NULL CHECK (holiday_minutes IS NULL OR (holiday_minutes >= 0));
ALTER TABLE payroll_draft_lines ADD COLUMN leave_used_exact NUMERIC(16,6) NULL;
ALTER TABLE payroll_draft_lines ADD COLUMN leave_remaining_exact NUMERIC(16,6) NULL;

COMMENT ON COLUMN payroll_draft_lines.work_days_exact IS 'pd:personal — days worked in the period, exact to six decimals; combinable personal identifier';
COMMENT ON COLUMN payroll_draft_lines.paid_holiday_days_exact IS 'pd:personal — weekday paid public holiday count, exact to six decimals; combinable personal identifier';
COMMENT ON COLUMN payroll_draft_lines.regular_minutes IS 'pd:personal — regular working time in whole minutes; combinable personal identifier';
COMMENT ON COLUMN payroll_draft_lines.overtime_minutes IS 'pd:personal — overtime in whole minutes; combinable personal identifier';
COMMENT ON COLUMN payroll_draft_lines.night_minutes IS 'pd:personal — night work in whole minutes; combinable personal identifier';
COMMENT ON COLUMN payroll_draft_lines.holiday_minutes IS 'pd:personal — holiday work in whole minutes; combinable personal identifier';
COMMENT ON COLUMN payroll_draft_lines.leave_used_exact IS 'pd:personal — annual leave days used, exact to six decimals; combinable personal identifier';
COMMENT ON COLUMN payroll_draft_lines.leave_remaining_exact IS 'pd:personal — annual leave days remaining, exact to six decimals; combinable personal identifier';

-- A number a spreadsheet cell states: digits with an optional decimal point
-- ('8', '8.', '.5', '8.5') or with thousands separators ('1,234.5'). Anything
-- else, a sign included, is NULL.
CREATE FUNCTION payroll_cell_number(raw TEXT) RETURNS NUMERIC
LANGUAGE sql IMMUTABLE AS $$
SELECT CASE
    WHEN btrim(raw) ~ '^([0-9]{1,9}([.][0-9]*)?|[.][0-9]+)$' THEN btrim(raw)::numeric
    WHEN btrim(raw) ~ '^[0-9]{1,3}(,[0-9]{3}){1,2}([.][0-9]*)?$' THEN replace(btrim(raw), ',', '')::numeric
END $$;

-- Whole minutes a cell states as hours ('8.5') or as 'h:mm' ('8:30'); NULL when
-- the hours do not make whole minutes: such a cell is refused, never rounded.
CREATE FUNCTION payroll_cell_minutes(raw TEXT) RETURNS BIGINT
LANGUAGE sql IMMUTABLE AS $$
SELECT CASE
    WHEN btrim(raw) ~ '^[0-9]{1,9}:[0-5][0-9]$'
        THEN split_part(btrim(raw), ':', 1)::bigint * 60 + split_part(btrim(raw), ':', 2)::bigint
    WHEN payroll_cell_number(raw) * 60 = trunc(payroll_cell_number(raw) * 60)
        THEN (payroll_cell_number(raw) * 60)::bigint
END $$;

-- Days a cell states, at most six decimals; NULL otherwise.
CREATE FUNCTION payroll_cell_days(raw TEXT) RETURNS NUMERIC
LANGUAGE sql IMMUTABLE AS $$
SELECT CASE WHEN payroll_cell_number(raw) = round(payroll_cell_number(raw), 6)
            THEN payroll_cell_number(raw) END
$$;
