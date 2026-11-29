-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Correct the Korean long-term care premium assessment boundary.
-- contract-of: 0210
-- migration-backfill: Realign the two 2026 Korean reference rows. Historical payroll calculations and disbursements retain their recorded figures.
-- Act 21690, supplementary Article 3, applies the amended Article 9 ratio to
-- the assessment month containing commencement. Keep the actual November 27
-- commencement date on the citation and the November 1 assessment boundary.
ALTER TABLE payroll_statutory_rates
    DROP CONSTRAINT payroll_statutory_rates_not_backdated_before_instrument,
    ADD CONSTRAINT payroll_statutory_rates_not_backdated_before_instrument CHECK (
        effective_from >= enforced_on OR (
            country_code IS NOT DISTINCT FROM 'KR' AND code = 'LONG_TERM_CARE_TOTAL'
            AND promulgation_ko = '법률 제21690호' AND enforced_on = DATE '2026-11-27'
            AND effective_from = DATE '2026-11-01' AND article_ko LIKE '%부칙 제3조%'
        )
    );

UPDATE payroll_statutory_rates
SET effective_to_exclusive = DATE '2026-11-01'
WHERE country_code = 'KR' AND code = 'LONG_TERM_CARE_TOTAL'
  AND effective_from = DATE '2026-01-01' AND effective_to_exclusive = DATE '2026-11-27';

UPDATE payroll_statutory_rates
SET effective_from = DATE '2026-11-01',
    article_ko = '제9조제1항 및 부칙 제3조',
    source_url = 'https://www.law.go.kr/LSW/lsInfoR.do?chrClsCd=010202&efYd=20261127&lsiSeq=286217',
    retrieved_on = DATE '2026-11-29',
    provenance_ko = 'Act 21690, supplementary article 3 applies the amended ratio to premiums for the month containing commencement. The November 2026 assessment uses 0.1314 for the entire month.'
WHERE country_code = 'KR' AND code = 'LONG_TERM_CARE_TOTAL'
  AND effective_from = DATE '2026-11-27' AND enforced_on = DATE '2026-11-27';
