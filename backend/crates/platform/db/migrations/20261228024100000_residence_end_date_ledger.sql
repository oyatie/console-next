-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Widen the correction ledger's field list by the last day of a stay and clear it when a void record's personal data is destroyed; the ledger admits every value it did before, so a binary from before this release runs unchanged.
-- contract-of: 20261216030100000
SET LOCAL lock_timeout = '2s';

-- One ledger row per changed item, as for the other personal facts.
ALTER TABLE employee_corrections DROP CONSTRAINT employee_corrections_field_check;
ALTER TABLE employee_corrections ADD CONSTRAINT employee_corrections_field_check CHECK (field IN (
    'name', 'phone', 'job', 'work_email', 'id_type',
    'hire_date', 'exit_date', 'birth_date', 'employee_number',
    'employment_type', 'base_pay', 'pay_unit', 'probation_end_date',
    'position_id', 'position', 'worksite_name', 'worksite_address',
    'sex', 'address', 'careers', 'exit_reason', 'register_note',
    'name_hanja', 'name_en', 'nationality', 'personal_email',
    'emergency_contacts', 'photo', 'group_service_start_date',
    'grade_id', 'job_title_id', 'position_kind_id', 'job_id', 'job_family_id',
    'residence_status', 'residence_end_date', 'first_hire_date', 'leave_base_date', 'leave_settlement_basis',
    'work_arrangement', 'qualifications', 'severance_interim_date'
));

-- The last day of the stay goes with the other personal facts; the rest of the function is unchanged.
CREATE OR REPLACE FUNCTION employee_personal_facts_destroy_with_pii() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    UPDATE employee_personal_facts SET
        name_hanja = NULL, name_en = NULL, nationality = NULL, personal_email = NULL,
        photo_upload_id = NULL, group_service_start_date = NULL, residence_status = NULL,
        residence_end_date = NULL,
        first_hire_date = NULL, leave_base_date = NULL, leave_settlement_basis = NULL,
        work_arrangement = NULL, qualifications = NULL, severance_interim_date = NULL,
        updated_at = now()
     WHERE org_id = NEW.org_id AND employee_id = NEW.id;
    UPDATE employee_register_facts SET register_note = NULL, address_id = NULL, sex = NULL,
        career_none = NULL, exit_reason_code = NULL, updated_at = now()
     WHERE org_id = NEW.org_id AND employee_id = NEW.id;
    DELETE FROM employee_addresses WHERE org_id = NEW.org_id AND employee_id = NEW.id;
    DELETE FROM employee_careers WHERE org_id = NEW.org_id AND employee_id = NEW.id;
    DELETE FROM employee_emergency_contacts WHERE org_id = NEW.org_id AND employee_id = NEW.id;
    RETURN NEW;
END $$;
