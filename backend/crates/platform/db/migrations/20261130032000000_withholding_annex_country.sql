-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- migration-backfill: Classify the two Korean Annex 2 citations added after the reference register's jurisdiction backfill.
SET LOCAL lock_timeout = '2s';

UPDATE payroll_statutory_rates
SET country_code = 'KR'
WHERE country_code IS NULL
  AND code = 'SIMPLIFIED_WITHHOLDING_TABLE'
  AND effective_from IN (DATE '2026-01-01', DATE '2026-10-01');
