-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- migration-backfill: Describe the executable monthly withholding grid without changing review status or issued payroll records.
SET LOCAL lock_timeout = '2s';

UPDATE payroll_statutory_rates
SET provenance_ko = replace(
    replace(
        replace(provenance_ko, '미탑재. ', ''),
        '미탑재 — 커널은 세액을 추정하지 않는다. ', ''),
    '금액표 자동 계산은 미탑재.', '')
    || ' 국가법령정보센터의 2026년 1월 1일 및 10월 1일 시행본 별표 2에서 646개 구간과 1천만원 기준행을 대조하여 탑재함. 거주자 일반 월급여는 확인된 근로자 신고 자료를 적용한다.'
WHERE code = 'SIMPLIFIED_WITHHOLDING_TABLE'
  AND effective_from >= DATE '2026-01-01' AND effective_from < DATE '2027-01-01';
