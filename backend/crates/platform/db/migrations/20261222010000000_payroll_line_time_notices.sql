-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — Unreadable hour and day cells become line notices; leave balances keep their sign.
SET LOCAL lock_timeout = '2s';

-- No pay is worked out from a line's hour and day cells, so a cell the roster
-- cannot read is noted here and never holds the line. Each entry is
-- SOURCE_TIME_UNREADABLE:<field>. NULL is a row the previous release wrote,
-- read as no notices.
ALTER TABLE payroll_draft_lines ADD COLUMN notices JSONB NULL CHECK (notices IS NULL OR (jsonb_typeof(notices) = 'array'));
COMMENT ON COLUMN payroll_draft_lines.notices IS 'pd:personal — codes of the line''s source cells that could not be read; combinable personal identifier';

-- A leave balance may be negative (leave taken in advance): '-1.5' is -1.5 days.
CREATE FUNCTION payroll_cell_signed_days(raw TEXT) RETURNS NUMERIC
LANGUAGE sql IMMUTABLE AS $$
SELECT CASE WHEN btrim(raw) LIKE '-%' THEN -payroll_cell_days(substr(btrim(raw), 2))
            ELSE payroll_cell_days(raw) END
$$;
