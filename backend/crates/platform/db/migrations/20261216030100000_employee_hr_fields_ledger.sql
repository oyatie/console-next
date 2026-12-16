-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Widen the correction ledger's field list and let the void tombstone clear the personal facts; the ledger admits every value it did before and the tombstone keeps its signature, so a binary from before this release runs unchanged.
-- contract-of: 0355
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
    'residence_status', 'first_hire_date', 'leave_base_date', 'leave_settlement_basis',
    'work_arrangement', 'qualifications', 'severance_interim_date'
));

-- A voided record's personal data is destroyed after its retention; the personal facts and the
-- register note were left behind. Same signature and grants as before.
CREATE OR REPLACE FUNCTION employee_void_destroy_pii(p_employee UUID, p_release_number BOOLEAN)
RETURNS VOID
LANGUAGE plpgsql VOLATILE SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
    v_org UUID := NULLIF(current_setting('app.current_org', true), '')::uuid;
BEGIN
    IF v_org IS NULL THEN
        RAISE EXCEPTION 'employee tombstone needs an armed tenant';
    END IF;
    PERFORM set_config('app.include_voided', 'on', true);
    PERFORM 1 FROM employees
      WHERE org_id = v_org AND id = p_employee
        AND employment_status = 'VOIDED' AND pii_destroyed_at IS NULL
      FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'employee tombstone refused: % is not a void record with personal data', p_employee;
    END IF;

    PERFORM set_config('app.pii_destruction','on',true);
    UPDATE employees SET
        name = '(파기됨)', org_unit = NULL, job = NULL, position = NULL,
        worksite_name = NULL, worksite_address = NULL, birth_date = NULL,
        work_email = NULL, id_type = NULL, raw_row = '{}'::jsonb,
        employee_number = CASE WHEN p_release_number THEN NULL ELSE employee_number END,
        -- A console registration's source_key is 'console:' || 사번 (0183).
        source_key = CASE WHEN p_release_number THEN 'voided:' || id::text ELSE source_key END,
        pii_destroyed_at = now(), updated_at = now()
     WHERE org_id = v_org AND id = p_employee;
    UPDATE employee_employment_profiles SET
        phone_e164 = NULL, base_pay = NULL, base_pay_won = NULL, pay_unit = NULL,
        contract_start_date = NULL, contract_end_date = NULL, probation_end_date = NULL
     WHERE org_id = v_org AND employee_id = p_employee;
    UPDATE employee_corrections SET old_value = NULL, new_value = 'null'::jsonb
     WHERE org_id = v_org AND employee_id = p_employee;
    -- The personal facts beside the record (nationality, residence status, the dates and lists
    -- an import or an edit recorded) and the register's free note go with the rest.
    UPDATE employee_personal_facts SET
        name_hanja = NULL, name_en = NULL, nationality = NULL, personal_email = NULL,
        photo_upload_id = NULL, group_service_start_date = NULL, residence_status = NULL,
        first_hire_date = NULL, leave_base_date = NULL, leave_settlement_basis = NULL,
        work_arrangement = NULL, qualifications = NULL, severance_interim_date = NULL,
        updated_at = now()
     WHERE org_id = v_org AND employee_id = p_employee;
    UPDATE employee_register_facts SET register_note = NULL, updated_at = now()
     WHERE org_id = v_org AND employee_id = p_employee;

    -- The person's history, unless another live record names the same person.
    PERFORM set_config('app.pii_destruction', 'on', true);
    UPDATE person_revisions r SET attributes = '{}'::jsonb, receipt = '{}'::jsonb
      FROM employee_person_bindings b
     WHERE b.org_id = v_org AND b.employee_id = p_employee
       AND r.org_id = v_org AND r.person_id = b.person_id
       AND NOT EXISTS (
           SELECT 1 FROM employee_person_bindings o
             JOIN employees e ON e.org_id = o.org_id AND e.id = o.employee_id
            WHERE o.org_id = v_org AND o.person_id = b.person_id
              AND o.employee_id <> p_employee AND e.voided_at IS NULL);
    -- Canonical erasure also clears the retained account snapshots and review evidence.
    UPDATE users u SET display_name=e.name,phone=NULL FROM employees e
    WHERE e.org_id=v_org AND e.id=p_employee AND u.org_id=v_org
      AND u.person_id=console_employee_person(v_org,p_employee)
      AND NOT EXISTS(SELECT 1 FROM employee_person_bindings b JOIN employees other
          ON other.org_id=b.org_id AND other.id=b.employee_id
          WHERE b.org_id=v_org AND b.person_id=u.person_id AND other.voided_at IS NULL);
    DELETE FROM person_binding_reviews r WHERE r.org_id=v_org AND
      ((r.subject_kind='EMPLOYEE' AND r.subject_id=p_employee)
       OR (r.subject_kind='ACCOUNT' AND EXISTS(SELECT 1 FROM users u WHERE u.org_id=v_org AND u.id=r.subject_id
           AND u.person_id=console_employee_person(v_org,p_employee))));
    UPDATE person_binding_reviews r SET evidence=jsonb_set(r.evidence,'{candidates}',
        (SELECT jsonb_agg(CASE WHEN c->>'employee_id'=p_employee::TEXT THEN c-'birth_date' ELSE c END)
         FROM jsonb_array_elements(r.evidence->'candidates') c))
    WHERE r.org_id=v_org AND EXISTS(SELECT 1 FROM jsonb_array_elements(r.evidence->'candidates') c WHERE c->>'employee_id'=p_employee::TEXT);
    IF console_employee_person(v_org,p_employee) IS NOT NULL AND NOT EXISTS(SELECT 1 FROM employee_person_bindings b JOIN employees other
        ON other.org_id=b.org_id AND other.id=b.employee_id
        WHERE b.org_id=v_org AND b.person_id=console_employee_person(v_org,p_employee) AND other.voided_at IS NULL) THEN
        PERFORM console_revise_person_facts(v_org,console_employee_person(v_org,p_employee),
            (SELECT jsonb_build_object('display_name',e.name,'phone',NULL,'birth_date',NULL)
             FROM employees e WHERE e.org_id=v_org AND e.id=p_employee),NULL);
    END IF;
    PERFORM set_config('app.pii_destruction', 'off', true);
    PERFORM set_config('app.include_voided', 'off', true);
END $$;
