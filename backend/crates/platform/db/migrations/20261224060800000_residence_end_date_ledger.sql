-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Widen the correction ledger's field list by the last day of a stay and clear it when a void record's personal data is destroyed; the ledger admits every value it did before, so a binary from before this release runs unchanged.
-- contract-of: 20261216030100000
SET LOCAL lock_timeout = '2s';

-- First, because an edit of a person locks them before the ledger too.
-- The last day of the stay goes when a void record's personal data is destroyed, by a trigger of its own:
-- a later rewrite of the shared one cannot drop it.
CREATE FUNCTION employee_residence_end_destroy_with_pii() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    UPDATE employee_personal_facts SET residence_end_date = NULL, updated_at = now()
     WHERE org_id = NEW.org_id AND employee_id = NEW.id;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION employee_residence_end_destroy_with_pii() FROM PUBLIC, console_rt;
CREATE TRIGGER trg_employee_residence_end_destroy_with_pii
    AFTER UPDATE OF pii_destroyed_at ON employees
    FOR EACH ROW WHEN (OLD.pii_destroyed_at IS NULL AND NEW.pii_destroyed_at IS NOT NULL)
    EXECUTE FUNCTION employee_residence_end_destroy_with_pii();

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
