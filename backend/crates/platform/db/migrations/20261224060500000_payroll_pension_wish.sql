-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — What somebody wishes of a pension that they need not pay.
SET LOCAL lock_timeout = '2s';

-- Hired after the 1st, somebody owes no pension for that month, and after 60 none at all, unless they ask to pay it. The line
-- keeps what they said through every new calculation; the previous release neither reads nor writes it.
ALTER TABLE payroll_draft_lines ADD COLUMN pension_wished BOOLEAN;
COMMENT ON COLUMN payroll_draft_lines.pension_wished IS 'pd:personal — whether the person asked to pay a pension they do not owe, for the month they start in or after 60; NULL until they said so; combinable personal identifier';
