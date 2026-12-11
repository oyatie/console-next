-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Register the 2027 Korean statutory rows, mark the ones carried forward pending promulgation, and record which payslip lines used them.
-- contract-of: 0210
-- migration-backfill: Inserts only. No existing statutory row or payroll calculation is updated; corrected provenance is a new insert-only revision.
SET LOCAL lock_timeout = '2s';

-- A provisional row is the instrument in force, used for a period whose announced
-- change is not yet promulgated. A later revision supersedes it by insert, never by update.
ALTER TABLE payroll_statutory_rates ADD COLUMN provisional BOOLEAN NOT NULL DEFAULT FALSE;
COMMENT ON COLUMN payroll_statutory_rates.provisional IS
    'pd:none — true when the row is carried forward pending promulgation of an announced change';

INSERT INTO payroll_statutory_rates (
    country_code, code, effective_from, effective_to_exclusive, rate_num, rate_den,
    floor_won, cap_won, basis, bearer, instrument_ko, article_ko, promulgation_ko,
    enforced_on, source_url, retrieved_on, provenance_ko, provisional
) VALUES
    ('KR', 'LONG_TERM_CARE_TOTAL', DATE '2027-01-01', DATE '2028-01-01', 1314, 10000, NULL, NULL,
     'HEALTH_INSURANCE_PREMIUM', 'HALF_EACH', '노인장기요양보험법',
     '제9조제1항(건강보험료율 대비 장기요양보험료율의 비율) 및 제2항 → 같은 법 시행령 제4조(장기요양보험료율 100만분의 9,448)',
     '법률 제21690호', DATE '2026-11-27',
     'https://www.law.go.kr/LSW/lsInfoR.do?chrClsCd=010202&efYd=20261127&lsiSeq=286217', DATE '2026-12-11',
     '2026-12-11 law.go.kr 연혁(lsId=010526) 재확인: 노인장기요양보험법 시행령 제4조는 100만분의 9,448 그대로이며 최신 개정은 대통령령 제36325호다. 장기요양위원회가 2026-10-30 의결한 2027년 장기요양보험료율 0.9994%(건강보험료 대비 13.90%)는 시행령 개정 전이므로, 법률 제21690호 제9조제1항에 따른 현행 비율 1314/10000을 잠정 적용한다. 개정 시행령이 공포되면 새 개정 행으로 차액을 정산한다.',
     TRUE),
    ('KR', 'HEALTH_PREMIUM_BAND', DATE '2027-01-01', DATE '2028-01-01', NULL, NULL, 20160, 9183480,
     'MONTHLY_REMUNERATION', 'NOT_APPLICABLE', '월별 건강보험료액의 상한과 하한에 관한 고시',
     '직장가입자의 보수월액보험료 — 상한 9,183,480원 / 하한 20,160원',
     '보건복지부고시 제2025-222호 (발령 2025. 12. 24.)', DATE '2026-01-01',
     'https://www.law.go.kr/LSW/admRulInfoR.do?admRulSeq=2100000270472', DATE '2026-12-11',
     '2026-12-11 국민건강보험공단 법령정보에서 고시 본문을 읽음: 보건복지부고시 제2025-222호(발령 2025-12-24, 2026-01-01 시행, 재검토기한 2026-12-31), 상한 9,183,480원·하한 20,160원. 2027년 고시를 찾지 못해 이 상·하한을 2027년에 잠정 적용한다. 새 고시가 발령되면 새 개정 행으로 차액을 정산한다.',
     TRUE),
    ('KR', 'SIMPLIFIED_WITHHOLDING_TABLE', DATE '2027-01-01', DATE '2028-01-01', NULL, NULL, NULL, NULL,
     'NOT_APPLICABLE', 'NOT_APPLICABLE', '소득세법 시행령 별표 2 (근로소득 간이세액표)',
     '별표 2 주3 (2026. 2. 27. 개정) — 공제대상 자녀 1명 20,830원, 2명 45,830원, 2명 초과 시 1명당 33,330원 추가',
     '대통령령 제36737호', DATE '2026-10-01',
     'https://www.law.go.kr/LSW/lsInfoR.do?lsiSeq=290841&efYd=20261001', DATE '2026-12-11',
     '2026-12-11 law.go.kr 연혁(lsId=003956) 확인: 2026-12-03 시행본(대통령령 제36878호, lsiSeq 292131)과 2027-01-01 시행본(대통령령 제36129호 연혁, lsiSeq 283631)의 별표 2 HWP 파일은 2026-10-01 시행본(대통령령 제36737호, lsiSeq 290841)의 별표 2 파일과 바이트 단위로 같고, PDF는 생성일 메타데이터만 다르다. 따라서 2026-10-01 시행 별표 2가 2027-01-01에도 시행 중이다. 잠정 행이 아니라 시행 중인 별표이며, 개정되면 그 시행일부터 새 행이 적용된다.',
     FALSE);

-- Insert-only provenance revisions. The latest revision of a row supplies both the
-- text the register serves and the row's provisional status, which every revision
-- restates so a later correction can never drop it by omission.
CREATE TABLE payroll_statutory_rate_provenance (
    country_code         TEXT     NOT NULL CHECK (btrim(country_code) <> ''),
    code                 TEXT     NOT NULL CHECK (btrim(code) <> ''),
    effective_from       DATE     NOT NULL,
    revision             SMALLINT NOT NULL CHECK (revision >= 1),
    provisional_override BOOLEAN  NOT NULL,
    instrument_ko        TEXT     NOT NULL CHECK (btrim(instrument_ko) <> ''),
    article_ko           TEXT     NOT NULL CHECK (btrim(article_ko) <> ''),
    promulgation_ko      TEXT     NOT NULL CHECK (btrim(promulgation_ko) <> ''),
    enforced_on          DATE     NOT NULL,
    source_url           TEXT     NOT NULL CHECK (source_url LIKE 'https://www.law.go.kr/%'),
    retrieved_on         DATE     NOT NULL,
    retrieved_text_ko    TEXT     NOT NULL CHECK (btrim(retrieved_text_ko) <> ''),
    provenance_ko        TEXT     NOT NULL CHECK (btrim(provenance_ko) <> ''),
    PRIMARY KEY (country_code, code, effective_from, revision),
    FOREIGN KEY (code, effective_from)
        REFERENCES payroll_statutory_rates (code, effective_from)
        ON DELETE CASCADE
);

-- The owner's default privileges grant the runtime role full DML on every new
-- table, so read-only must be restated here, and on the register it revises.
REVOKE ALL ON payroll_statutory_rate_provenance FROM PUBLIC, console_rt;
GRANT SELECT ON payroll_statutory_rate_provenance TO console_rt;
REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON payroll_statutory_rates FROM console_rt;

COMMENT ON TABLE payroll_statutory_rate_provenance IS
    'pd:none — insert-only provenance and provisional-status revisions for payroll_statutory_rates';
COMMENT ON COLUMN payroll_statutory_rate_provenance.country_code IS
    'pd:none — jurisdiction owning the provenance revision';
COMMENT ON COLUMN payroll_statutory_rate_provenance.code IS
    'pd:none — statutory rate code referencing payroll_statutory_rates';
COMMENT ON COLUMN payroll_statutory_rate_provenance.effective_from IS
    'pd:none — effective start date referencing payroll_statutory_rates';
COMMENT ON COLUMN payroll_statutory_rate_provenance.revision IS
    'pd:none — increasing insert-only revision number; the highest is served';
COMMENT ON COLUMN payroll_statutory_rate_provenance.provisional_override IS
    'pd:none — provisional status as of this revision; replaces payroll_statutory_rates.provisional without updating the row';
COMMENT ON COLUMN payroll_statutory_rate_provenance.instrument_ko IS
    'pd:none — Korean legal instrument title cited by this revision';
COMMENT ON COLUMN payroll_statutory_rate_provenance.article_ko IS
    'pd:none — Korean article citation recorded in this revision';
COMMENT ON COLUMN payroll_statutory_rate_provenance.promulgation_ko IS
    'pd:none — promulgation identifier of the cited instrument';
COMMENT ON COLUMN payroll_statutory_rate_provenance.enforced_on IS
    'pd:none — enforcement date of the cited instrument';
COMMENT ON COLUMN payroll_statutory_rate_provenance.source_url IS
    'pd:none — official Korean law information center URL for the cited instrument';
COMMENT ON COLUMN payroll_statutory_rate_provenance.retrieved_on IS
    'pd:none — date the cited text was read';
COMMENT ON COLUMN payroll_statutory_rate_provenance.retrieved_text_ko IS
    'pd:none — Korean text read from the cited source';
COMMENT ON COLUMN payroll_statutory_rate_provenance.provenance_ko IS
    'pd:none — provenance note that supersedes the row text';

INSERT INTO payroll_statutory_rate_provenance (
    country_code, code, effective_from, revision, provisional_override,
    instrument_ko, article_ko, promulgation_ko, enforced_on, source_url,
    retrieved_on, retrieved_text_ko, provenance_ko
) VALUES
    ('KR', 'HEALTH_INSURANCE_TOTAL', DATE '2026-01-01', 1, FALSE,
     '국민건강보험법',
     '제76조제1항(보험료의 부담), 제107조(끝수 처리) → 국고금관리법 제47조제1항 (10원 미만의 단수는 계산하지 아니한다)',
     '법률 제20505호', DATE '2025-04-23',
     'https://www.law.go.kr/LSW/lsInfoR.do?lsiSeq=265877&efYd=20250423', DATE '2026-12-11',
     '제76조(보험료의 부담) ① 직장가입자의 보수월액보험료는 직장가입자와 다음 각 호의 구분에 따른 자가 각각 보험료액의 100분의 50씩 부담한다. … 제107조(끝수 처리) 보험료등과 보험급여에 관한 비용을 계산할 때 「국고금관리법」 제47조에 따른 끝수는 계산하지 아니한다. (2026-12-11 law.go.kr lsiSeq=265877 efYd=20250423, [시행 2025. 4. 23.] 법률 제20505호 본문에서 읽음)',
     '요율은 2026-01-01 시행본을 eflaw로 직접 읽음 (법령ID 002813, MST 280453, 대통령령 제35931호) — 제44조제1항의 최종 개정은 2025.12.23이며 제36116호(시행 2026-02-19)는 이 조문을 건드리지 않았다. 종전 인용 「제36116호, 시행 2026-02-19」은 이 행의 effective_from(2026-01-01)보다 7주 늦은 문서였다. 50/50 분담(제76조제1항)과 10원 절사(제107조)는 이 행의 effective_from에 시행 중인 슬라이스에서 읽음 — MST 265877, efYd 20250423, 법률 제20505호. 종전 인용 「법률 제21065호」는 시행 2026-01-02로 이 행보다 하루 늦은 슬라이스였다. 총액은 10원 절사 후 상·하한 고시로 클램프한다. 근로자 부담분(총액의 100분의 50)도 제107조와 국고금관리법 제47조제1항에 따라 10원 미만을 절사하고, 사용자가 총액에서 근로자 부담분을 뺀 나머지를 부담한다.'),
    ('KR', 'HEALTH_INSURANCE_TOTAL', DATE '2027-01-01', 1, FALSE,
     '국민건강보험법',
     '제76조제1항(보험료의 부담), 제107조(끝수 처리) → 국고금관리법 제47조제1항 (10원 미만의 단수는 계산하지 아니한다)',
     '법률 제21687호', DATE '2027-01-01',
     'https://www.law.go.kr/LSW/lsInfoR.do?lsiSeq=286213&efYd=20270101', DATE '2026-12-11',
     '제76조(보험료의 부담) ① 직장가입자의 보수월액보험료는 직장가입자와 다음 각 호의 구분에 따른 자가 각각 보험료액의 100분의 50씩 부담한다. … 제107조(끝수 처리) 보험료등과 보험급여에 관한 비용을 계산할 때 「국고금관리법」 제47조에 따른 끝수는 계산하지 아니한다. (2026-12-11 law.go.kr lsiSeq=286213 efYd=20270101, [시행 2027. 1. 1.] 법률 제21687호 본문에서 읽음)',
     '2026-10-27 LSW 20270101 시행본을 읽음. 대통령령 제36675호 제44조제1항 719/10000, 법률 제21687호 제76조제1항 분담·제107조 끝수 확인. 요율은 공포된 시행본이므로 이 행은 잠정이 아니다. 근로자 부담분은 10원 미만을 절사하고 사용자가 총액과의 차액을 부담한다. 2026-12-11 확인 시 2027년 월별 건강보험료액 상·하한 고시를 찾지 못해 보건복지부고시 제2025-222호의 상·하한(20,160원~9,183,480원)을 잠정 적용하며, 그 상·하한으로 판정한 금액은 잠정으로 표시한다.'),
    ('KR', 'EMPLOYMENT_INSURANCE_EMPLOYEE', DATE '2027-01-01', 1, TRUE,
     '고용보험 및 산업재해보상보험의 보험료징수 등에 관한 법률 시행령',
     '제12조제1항제2호 실업급여 18/1000; 법률 제21472호 제13조제2항 근로자 1/2 부담',
     '대통령령 제35935호', DATE '2025-12-23',
     'https://www.law.go.kr/LSW/lsHstListR.do?lsId=009842', DATE '2026-12-11',
     '시행령 연혁의 최신 행: [시행 2025. 12. 23.] [대통령령 제35935호, 2025. 12. 23., 일부개정] — 시행일자 2027-01-01 이후의 행은 없다.',
     '2026-12-11 law.go.kr 연혁(lsId=009842) 재확인: 최신 시행령은 대통령령 제35935호(2025-12-23 시행)로 제12조제1항제2호 실업급여 보험료율 18/1000, 근로자 9/1000이다. 고용노동부가 2026-09-01 고용보험위원회 심의 결과로 발표한 2027년 실업급여 보험료율 2.0%(노동자·사용자 각 0.1%p 인상, 고용노동부 보도자료 news_seq=19866)는 시행령 미공포이므로 현행 9/1000을 잠정 적용한다. 개정 시행령이 공포되면 새 개정 행으로 차액을 정산한다.');

-- Deduction codes of each line computed from a provisional row; old releases write the empty default.
ALTER TABLE payroll_line_calculations ADD COLUMN provisional_rate_codes TEXT[] NOT NULL DEFAULT '{}';
COMMENT ON COLUMN payroll_line_calculations.provisional_rate_codes IS
    'pd:personal — employee-linked payroll calculation: deduction codes computed from a provisional statutory row';

-- The view expanded c.* when it was created, so it is recreated to carry the new column.
CREATE OR REPLACE VIEW payroll_current_line_calculations WITH (security_invoker=true) AS
SELECT c.* FROM payroll_line_calculations c
JOIN payroll_draft_lines l ON (l.org_id,l.run_id,l.id)=(c.org_id,c.run_id,c.line_id)
JOIN (
    SELECT org_id,run_id,max(version) AS version FROM payroll_line_calculations GROUP BY org_id,run_id
) latest ON (latest.org_id,latest.run_id,latest.version)=(c.org_id,c.run_id,c.version)
WHERE l.calculation_status IN ('READY_FOR_REVIEW','APPROVED','ISSUED');

GRANT INSERT (provisional_rate_codes) ON public.payroll_line_calculations TO console_rt;
