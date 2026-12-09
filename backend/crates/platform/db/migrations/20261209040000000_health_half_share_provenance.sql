-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Record resolved health insurance half-share truncation provenance.
-- contract-of: 0210
-- migration-backfill: Update the 2026 Korean health insurance provenance note to reflect Trunc10 employee half-share rounding with employer residual.
UPDATE payroll_statutory_rates
SET provenance_ko = '2026-01-01 NHIA Enforcement Decree Art. 44(1) (Presidential Decree No. 35931, rate 719/10,000), NHIA Art. 76(1) (50/50 split) and Art. 107 / National Treasury Management Act Art. 47(1) (Act No. 20505). Total premium truncates below 10 KRW then clamps to statutory band; employee half-share truncates below 10 KRW (LSA Art. 43 worker protection) and employer absorbs the 10-KRW residual.'
WHERE country_code = 'KR'
  AND code = 'HEALTH_INSURANCE_TOTAL'
  AND effective_from = DATE '2026-01-01';
