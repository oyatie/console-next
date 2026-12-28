-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- The last day of the recorded stay, beside the residence status: from 60 days before it, whoever manages
-- the record has a task. NULL is not entered, or a stay without an end; nothing is defaulted.
-- Nullable with no default, so a binary from before this release reads and writes the table unchanged.
ALTER TABLE employee_personal_facts ADD COLUMN residence_end_date DATE NULL
    CHECK (residence_end_date IS NULL OR (residence_end_date >= DATE '1900-01-01'));

GRANT UPDATE (residence_end_date) ON public.employee_personal_facts TO console_rt;

COMMENT ON COLUMN employee_personal_facts.residence_end_date IS 'pd:personal — last day of the recorded stay';
