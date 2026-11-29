-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Adjust existing withholding reference periods and add two official Annex versions.
-- contract-of: 0210
-- migration-backfill: Complete 2026 Annex coverage and correct the March 1 application date in the Korean reference register. Existing payroll snapshots retain their recorded sources.
SET LOCAL lock_timeout = '2s';

-- Decree 36129 was issued on February 27. Supplementary Article 15 separately
-- specifies which withholdings are covered by the amended Annex 2.
UPDATE payroll_statutory_rates
SET effective_from = DATE '2026-03-01',
    article_ko = '별표 2 및 부칙 제15조 — 2026-03-01 이후 원천징수분부터 적용, 별표HWP파일명 law0039562026022736129KC_000200E_20260227.hwp (주3 자녀세액공제 1명 20,830원)',
    source_url = 'https://www.law.go.kr/lsRvsDocListP.do?lsId=003956',
    retrieved_on = DATE '2026-11-29'
WHERE code = 'SIMPLIFIED_WITHHOLDING_TABLE' AND effective_from = DATE '2026-02-27';

UPDATE payroll_statutory_rates
SET effective_to_exclusive = DATE '2026-03-01'
WHERE code = 'SIMPLIFIED_WITHHOLDING_TABLE' AND effective_from = DATE '2026-01-02';

UPDATE payroll_statutory_rates
SET effective_to_exclusive = DATE '2026-10-01'
WHERE code = 'SIMPLIFIED_WITHHOLDING_TABLE' AND effective_from = DATE '2026-07-01';

INSERT INTO payroll_statutory_rates
    (code, effective_from, effective_to_exclusive, basis, bearer, instrument_ko, article_ko,
     promulgation_ko, enforced_on, source_url, retrieved_on, provenance_ko)
VALUES
    ('SIMPLIFIED_WITHHOLDING_TABLE', DATE '2026-01-01', DATE '2026-01-02', 'NOT_APPLICABLE', 'NOT_APPLICABLE',
     '소득세법 시행령 별표 2 (근로소득 간이세액표)', '별표 2 주3 (2024. 2. 29. 개정) — 공제대상 자녀 1명 12,500원, 2명 29,160원, 2명 초과 시 1명당 25,000원 추가',
     '대통령령 제36000호', DATE '2026-01-01', 'https://www.law.go.kr/LSW/lsInfoR.do?lsiSeq=282539&efYd=20260101',
     DATE '2026-11-29', '시행일을 지정하여 별표 2 원문을 대조함. 금액표 자동 계산은 미탑재.'),
    ('SIMPLIFIED_WITHHOLDING_TABLE', DATE '2026-10-01', DATE '2027-01-01', 'NOT_APPLICABLE', 'NOT_APPLICABLE',
     '소득세법 시행령 별표 2 (근로소득 간이세액표)', '별표 2 주3 (2026. 2. 27. 개정) — 공제대상 자녀 1명 20,830원, 2명 45,830원, 2명 초과 시 1명당 33,330원 추가',
     '대통령령 제36737호', DATE '2026-10-01', 'https://www.law.go.kr/LSW/lsInfoR.do?lsiSeq=290841&efYd=20261001',
     DATE '2026-11-29', '시행일을 지정하여 별표 2 원문을 대조함. 금액표 자동 계산은 미탑재.');
