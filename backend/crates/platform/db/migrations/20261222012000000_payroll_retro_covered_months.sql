-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — A retro adjustment records the last month it covers.
SET LOCAL lock_timeout = '2s';

-- Retro pay for several months is not one month's wage, so withholding counts
-- the months a row covers: source_period to source_period_end. NULL is the one
-- month source_period: a settlement, or a row the previous release wrote.
ALTER TABLE payroll_retro_adjustments ADD COLUMN source_period_end TEXT NULL CHECK (source_period_end IS NULL OR (source_period_end ~ '^[0-9]{4}-(0[1-9]|1[0-2])$' AND source_period_end >= source_period));
COMMENT ON COLUMN payroll_retro_adjustments.source_period_end IS 'pd:none -- YYYY-MM last attribution period the adjustment covers';
