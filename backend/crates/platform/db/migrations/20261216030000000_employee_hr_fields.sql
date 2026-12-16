-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- Roster columns a client sends that had no home: residence status (비자분류), first hire date
-- (최초입사일), annual-leave base date (연차적용일) and settlement basis (연차정산), work arrangement
-- (근무형태), qualifications (자격증) and the severance interim-settlement date (퇴직금 중도정산일).
-- Optional company facts beside nationality: NULL is not entered and nothing is defaulted. None
-- feeds a calculation. The first hire date is not the group hire date: that one starts continuous
-- service for leave and severance, and a rehire after a settled exit must not count the first stint.
-- Every column is nullable with no default, so a binary from before this release reads and writes
-- the table unchanged.
ALTER TABLE employee_personal_facts ADD COLUMN residence_status TEXT NULL
    CHECK (residence_status IS NULL OR (residence_status ~ '^[A-Z]-[1-9][0-9]*$'));
ALTER TABLE employee_personal_facts ADD COLUMN first_hire_date DATE NULL
    CHECK (first_hire_date IS NULL OR (first_hire_date >= DATE '1900-01-01'));
ALTER TABLE employee_personal_facts ADD COLUMN leave_base_date DATE NULL
    CHECK (leave_base_date IS NULL OR (leave_base_date >= DATE '1900-01-01'));
ALTER TABLE employee_personal_facts ADD COLUMN leave_settlement_basis TEXT NULL
    CHECK (leave_settlement_basis IS NULL OR (leave_settlement_basis IN ('HIRE_DATE', 'FISCAL_YEAR')));
ALTER TABLE employee_personal_facts ADD COLUMN work_arrangement TEXT NULL
    CHECK (work_arrangement IS NULL OR (work_arrangement IN
        ('WEEKLY', 'STAGGERED', 'ROTATION', 'FLEXIBLE', 'SELECTIVE', 'DEEMED', 'DISCRETIONARY')));
ALTER TABLE employee_personal_facts ADD COLUMN qualifications JSONB NULL
    CHECK (qualifications IS NULL OR (jsonb_typeof(qualifications) = 'array'
        AND jsonb_array_length(qualifications) BETWEEN 1 AND 20));
ALTER TABLE employee_personal_facts ADD COLUMN severance_interim_date DATE NULL
    CHECK (severance_interim_date IS NULL OR (severance_interim_date >= DATE '1900-01-01'));

GRANT UPDATE (residence_status, first_hire_date, leave_base_date, leave_settlement_basis,
              work_arrangement, qualifications, severance_interim_date, updated_at)
    ON public.employee_personal_facts TO console_rt;

COMMENT ON COLUMN employee_personal_facts.residence_status IS 'pd:personal — 체류자격 code from residence_status_codes (top-level status, no subcategory)';
COMMENT ON COLUMN employee_personal_facts.first_hire_date IS 'pd:personal — 최초입사일; informational, never the hire date or the continuous-service start';
COMMENT ON COLUMN employee_personal_facts.leave_base_date IS 'pd:personal — 연차적용일 the company counts annual leave from';
COMMENT ON COLUMN employee_personal_facts.leave_settlement_basis IS 'pd:personal — 연차정산 basis: HIRE_DATE or FISCAL_YEAR';
COMMENT ON COLUMN employee_personal_facts.work_arrangement IS 'pd:personal — 근무형태, a working-time arrangement code';
COMMENT ON COLUMN employee_personal_facts.qualifications IS 'pd:personal — 자격증 names, a JSON list of 1 to 20 strings';
COMMENT ON COLUMN employee_personal_facts.severance_interim_date IS 'pd:personal — 퇴직금 중도정산일';
