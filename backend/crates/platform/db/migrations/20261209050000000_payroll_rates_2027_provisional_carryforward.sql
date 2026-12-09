-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Carry forward latest promulgated 2026 statutory rows into 2027 provisionally (pay on time and settle later).
-- migration-backfill: Insert provisional 2027 KR statutory rows for LTC, health premium band, and simplified withholding table, and update 2027 health and employment insurance provenance notes.
INSERT INTO payroll_statutory_rates (
    country_code, code, effective_from, effective_to_exclusive, rate_num, rate_den,
    floor_won, cap_won, basis, bearer, instrument_ko, article_ko, promulgation_ko,
    enforced_on, source_url, retrieved_on, provenance_ko
)
SELECT
    country_code, code, DATE '2027-01-01', DATE '2028-01-01', rate_num, rate_den,
    floor_won, cap_won, basis, bearer, instrument_ko, article_ko, promulgation_ko,
    enforced_on, source_url, DATE '2026-12-09',
    'Provisional 2027 carry-forward of the latest promulgated rate pending 2027 statutory revision; pay on time and settle any difference once revised.'
FROM payroll_statutory_rates
WHERE country_code = 'KR'
  AND (
    (code = 'LONG_TERM_CARE_TOTAL' AND effective_from = DATE '2026-11-01')
    OR (code = 'HEALTH_PREMIUM_BAND' AND effective_from = DATE '2026-01-01')
    OR (code = 'SIMPLIFIED_WITHHOLDING_TABLE' AND effective_from = DATE '2026-10-01')
  );

UPDATE payroll_statutory_rates
SET provenance_ko = '2027 health insurance rate (Presidential Decree No. 36675, 719/10,000; Act No. 21687 Art. 76(1) 50/50 split and Art. 107 Trunc10) paired with provisional 2027 carry-forward health premium band; pay on time and settle any difference once the 2027 band notice is promulgated.'
WHERE country_code = 'KR'
  AND code = 'HEALTH_INSURANCE_TOTAL'
  AND effective_from = DATE '2027-01-01';

UPDATE payroll_statutory_rates
SET provenance_ko = 'Provisional 2027 carry-forward of Presidential Decree No. 35935 (9/1,000 employee share; Act No. 21472 Art. 13(2)) pending any promulgated 2027 decree revision; pay on time and settle any difference once revised.'
WHERE country_code = 'KR'
  AND code = 'EMPLOYMENT_INSURANCE_EMPLOYEE'
  AND effective_from = DATE '2027-01-01';
