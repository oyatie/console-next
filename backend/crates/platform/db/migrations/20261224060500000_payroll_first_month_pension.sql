-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — Somebody may ask to pay the pension of the month they start in.
SET LOCAL lock_timeout = '2s';

-- Hired after the 1st, somebody owes no pension for that month unless they ask to pay it. The line keeps the wish through
-- every new calculation; the previous release neither reads nor writes it.
ALTER TABLE payroll_draft_lines ADD COLUMN pension_first_month BOOLEAN NOT NULL DEFAULT false;
COMMENT ON COLUMN payroll_draft_lines.pension_first_month IS 'pd:personal — whether the person asked to pay the pension of the month they start in; combinable personal identifier';
