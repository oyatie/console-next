-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Widen the correction ledger's field list by the contract end date; the ledger admits every value it did before, so a binary from before this release runs unchanged.
-- contract-of: 20261216030100000
SET LOCAL lock_timeout = '2s';

-- A roster import that changes a contract's end date records the old and the new one. The list is the
-- one before it, with the last day of a stay, and one more.
ALTER TABLE employee_corrections DROP CONSTRAINT employee_corrections_field_check;
ALTER TABLE employee_corrections ADD CONSTRAINT employee_corrections_field_check CHECK (field IN (
    'name', 'phone', 'job', 'work_email', 'id_type',
    'hire_date', 'exit_date', 'birth_date', 'employee_number',
    'employment_type', 'base_pay', 'pay_unit', 'probation_end_date', 'contract_end_date',
    'position_id', 'position', 'worksite_name', 'worksite_address',
    'sex', 'address', 'careers', 'exit_reason', 'register_note',
    'name_hanja', 'name_en', 'nationality', 'personal_email',
    'emergency_contacts', 'photo', 'group_service_start_date',
    'grade_id', 'job_title_id', 'position_kind_id', 'job_id', 'job_family_id',
    'residence_status', 'residence_end_date', 'first_hire_date', 'leave_base_date', 'leave_settlement_basis',
    'work_arrangement', 'qualifications', 'severance_interim_date'
));
