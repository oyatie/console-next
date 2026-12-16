-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
--
-- Rollback rehearsal (an older release on this schema): its binary calls employee_void_destroy_pii(uuid, boolean)
-- as before and gets the wider destruction; it never reads or writes employee_photo_purges, and the guards it
-- relies on refuse everything they refused before outside the destroy function.
-- Rollback: restore employee_void_destroy_pii as 20261023010000000 wrote it and the five guard functions as
--           this file found them (the first IF of each is the only change), then DROP TABLE employee_photo_purges.
SET LOCAL lock_timeout = '2s';

-- A destroyed person's photo object is removed from object storage after the destroy commits. The row names the
-- upload, whose key the drainer purges; the upload row stays (its key names only ids) and so does the tenant
-- erase's view of it. The first attempt waits past the photo upload's presign lifetime, so a PUT presigned
-- before the destroy cannot land after the purge.
CREATE TABLE employee_photo_purges (
    org_id          UUID        NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    upload_id       UUID        NOT NULL,
    next_attempt_at TIMESTAMPTZ NOT NULL,
    attempts        INTEGER     NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    last_error      TEXT        NULL CHECK (last_error IS NULL OR char_length(last_error) <= 500),
    PRIMARY KEY (org_id, upload_id),
    FOREIGN KEY (org_id, upload_id) REFERENCES employee_photo_uploads (org_id, id) ON DELETE CASCADE
);
CREATE INDEX employee_photo_purges_due_idx ON employee_photo_purges (org_id, next_attempt_at);
ALTER TABLE employee_photo_purges ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_photo_purges FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON employee_photo_purges
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);
REVOKE ALL ON employee_photo_purges FROM PUBLIC, console_rt;
GRANT SELECT, UPDATE, DELETE ON employee_photo_purges TO console_rt;
COMMENT ON TABLE employee_photo_purges IS 'Photo objects of destroyed people still to be removed from object storage; a row goes once its object is purged.';
COMMENT ON COLUMN employee_photo_purges.org_id IS 'pd:none — tenant scope';
COMMENT ON COLUMN employee_photo_purges.upload_id IS 'pd:none — the photo upload whose object is purged';
COMMENT ON COLUMN employee_photo_purges.next_attempt_at IS 'pd:none — when the drainer next tries';
COMMENT ON COLUMN employee_photo_purges.attempts IS 'pd:none — failed attempts so far';
COMMENT ON COLUMN employee_photo_purges.last_error IS 'pd:none — the object store''s last refusal, truncated';

-- The destroy also clears the person's own side records: home addresses, emergency contacts, former employers
-- and residence statuses go whole; the extra personal facts, register facts, bank-account attestation values,
-- roster field values, an import's before-image and an issued certificate's snapshot are cleared; every photo
-- upload is queued for purging. That runs wherever the destroy runs, the retention purge included.
-- A setup delete (void_mode SETUP) also clears the free text kept work records hold about the person: every comment,
-- note, reason and evidence reference that holds text becomes the destroyed-value marker the name takes (a NULL could
-- break a record's own rules), while ids, dates, codes and amounts stay.
CREATE OR REPLACE FUNCTION employee_void_destroy_pii(p_employee UUID, p_release_number BOOLEAN)
RETURNS VOID
LANGUAGE plpgsql VOLATILE SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
    v_org UUID := NULLIF(current_setting('app.current_org', true), '')::uuid;
    v_setup BOOLEAN;
    -- The destroyed-value marker every destroy has written (the name of a destroyed record).
    v_gone CONSTANT TEXT := U&'(\D30C\AE30\B428)';
BEGIN
    IF v_org IS NULL THEN
        RAISE EXCEPTION 'employee tombstone needs an armed tenant';
    END IF;
    PERFORM set_config('app.include_voided', 'on', true);
    SELECT void_mode = 'SETUP' INTO v_setup FROM employees
      WHERE org_id = v_org AND id = p_employee
        AND employment_status = 'VOIDED' AND pii_destroyed_at IS NULL
      FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'employee tombstone refused: % is not a void record with personal data', p_employee;
    END IF;

    PERFORM set_config('app.pii_destruction','on',true);
    UPDATE employees SET
        name = v_gone, org_unit = NULL, job = NULL, position = NULL,
        worksite_name = NULL, worksite_address = NULL, birth_date = NULL,
        work_email = NULL, id_type = NULL, raw_row = '{}'::jsonb,
        employee_number = CASE WHEN p_release_number THEN NULL ELSE employee_number END,
        -- A console registration's source_key is 'console:' || its employee number (0183).
        source_key = CASE WHEN p_release_number THEN 'voided:' || id::text ELSE source_key END,
        pii_destroyed_at = now(), updated_at = now()
     WHERE org_id = v_org AND id = p_employee;
    UPDATE employee_employment_profiles SET
        phone_e164 = NULL, base_pay = NULL, base_pay_won = NULL, pay_unit = NULL,
        contract_start_date = NULL, contract_end_date = NULL, probation_end_date = NULL
     WHERE org_id = v_org AND employee_id = p_employee;
    UPDATE employee_corrections SET old_value = NULL, new_value = 'null'::jsonb
     WHERE org_id = v_org AND employee_id = p_employee;

    -- The person's own side records.
    UPDATE employee_register_facts SET sex = NULL, address_id = NULL, register_note = NULL, updated_at = now()
     WHERE org_id = v_org AND employee_id = p_employee;
    DELETE FROM employee_addresses WHERE org_id = v_org AND employee_id = p_employee;
    DELETE FROM employee_emergency_contacts WHERE org_id = v_org AND employee_id = p_employee;
    DELETE FROM employee_careers WHERE org_id = v_org AND employee_id = p_employee;
    DELETE FROM employee_residence_statuses WHERE org_id = v_org AND employee_id = p_employee;
    DELETE FROM roster_field_values WHERE org_id = v_org AND employee_id = p_employee;
    INSERT INTO employee_photo_purges (org_id, upload_id, next_attempt_at)
    SELECT org_id, id, now() + interval '10 minutes' FROM employee_photo_uploads
     WHERE org_id = v_org AND employee_id = p_employee
    ON CONFLICT DO NOTHING;
    UPDATE employee_personal_facts SET name_en = NULL, name_hanja = NULL, nationality = NULL,
           personal_email = NULL, photo_upload_id = NULL, updated_at = now()
     WHERE org_id = v_org AND employee_id = p_employee;
    UPDATE employee_bank_account_attestations SET old_value = NULL, note = NULL
     WHERE org_id = v_org AND employee_id = p_employee;
    -- An UPDATED row keeps a before-image (its CHECK), now empty.
    UPDATE import_run_row_snapshots SET before = '{}'::jsonb
     WHERE org_id = v_org AND employee_id = p_employee AND before IS NOT NULL;
    UPDATE hr_certificates SET snapshot = '{}'::jsonb
     WHERE org_id = v_org AND employee_id = p_employee;

    -- A setup delete: the free text kept work records hold about the person.
    IF v_setup THEN
        UPDATE employee_lifecycle_events SET
            comment = CASE WHEN comment IS NOT NULL THEN v_gone END,
            cancel_reason = CASE WHEN cancel_reason IS NOT NULL THEN v_gone END
         WHERE org_id = v_org AND employee_id = p_employee
           AND (comment IS NOT NULL OR cancel_reason IS NOT NULL);
        UPDATE change_set_lines SET comment = v_gone
         WHERE org_id = v_org AND employee_id = p_employee AND comment <> '';
        UPDATE employee_corrections SET note = v_gone
         WHERE org_id = v_org AND employee_id = p_employee AND note IS NOT NULL;
        UPDATE employee_number_changes SET note = v_gone
         WHERE org_id = v_org AND employee_id = p_employee AND note IS NOT NULL;
        UPDATE org_unit_head_appointments SET note = v_gone
         WHERE org_id = v_org AND employee_id = p_employee AND note IS NOT NULL;
        UPDATE employee_exit_cases SET
            site_manager_note = v_gone,
            confirmation_note = CASE WHEN confirmation_note IS NOT NULL THEN v_gone END,
            closed_reason = CASE WHEN closed_reason IS NOT NULL THEN v_gone END,
            dismissal_notice_reason = CASE WHEN dismissal_notice_reason IS NOT NULL THEN v_gone END,
            dismissal_notice_evidence_ref = CASE WHEN dismissal_notice_evidence_ref IS NOT NULL THEN v_gone END
         WHERE org_id = v_org AND employee_id = p_employee;
        UPDATE employee_group_transfers SET consent_evidence_ref = v_gone,
            succession_evidence_ref = CASE WHEN succession_evidence_ref IS NOT NULL THEN v_gone END
         WHERE org_id = v_org AND employee_id = p_employee;
        UPDATE payroll_run_exceptions SET resolved_reason = v_gone
         WHERE org_id = v_org AND employee_id = p_employee AND resolved_reason IS NOT NULL;
        UPDATE hr_certificates SET purpose = v_gone,
            void_reason = CASE WHEN void_reason IS NOT NULL THEN v_gone END
         WHERE org_id = v_org AND employee_id = p_employee;
        UPDATE attendance_entries SET reason = v_gone
         WHERE org_id = v_org AND employee_id = p_employee AND reason IS NOT NULL;
        UPDATE attendance_schedule_layers SET
            cancel_reason = CASE WHEN cancel_reason IS NOT NULL THEN v_gone END,
            evidence_ref = CASE WHEN evidence_ref IS NOT NULL THEN v_gone END
         WHERE org_id = v_org AND employee_id = p_employee
           AND (cancel_reason IS NOT NULL OR evidence_ref IS NOT NULL);
        UPDATE attendance_overtime_approvals SET
            decision_reason = CASE WHEN decision_reason IS NOT NULL THEN v_gone END,
            non_work = CASE WHEN non_work ? 'evidence_ref' THEN jsonb_set(non_work, '{evidence_ref}', to_jsonb(v_gone)) ELSE non_work END
         WHERE org_id = v_org AND employee_id = p_employee
           AND (decision_reason IS NOT NULL OR non_work ? 'evidence_ref');
        UPDATE attendance_declared_overtime_approvals SET reason = v_gone
         WHERE org_id = v_org AND employee_id = p_employee;
    END IF;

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

-- The append-only guards of the work records a setup delete clears free text on let the destroy function
-- through (console_person_erasing() is true only inside it); everything else is refused as before.
CREATE OR REPLACE FUNCTION employee_lifecycle_events_append_only()
 RETURNS trigger
 LANGUAGE plpgsql
AS $function$
BEGIN
    IF TG_OP = 'UPDATE' AND console_person_erasing() THEN
        RETURN NEW;
    END IF;
    IF TG_OP = 'DELETE'
       AND current_setting('app.platform_force_remove_org', true) = 'on' THEN
        RETURN OLD;
    END IF;
    IF TG_OP = 'UPDATE'
       AND OLD.state = 'SCHEDULED'
       AND NEW.id = OLD.id
       AND NEW.org_id = OLD.org_id
       AND NEW.employee_id = OLD.employee_id
       AND NEW.event_type = OLD.event_type
       AND NEW.effective_date = OLD.effective_date
       AND NEW.created_by = OLD.created_by
       AND NEW.created_at = OLD.created_at THEN
        RETURN NEW;
    END IF;
    IF TG_OP = 'UPDATE' AND only_employment_id_filled(to_jsonb(OLD), to_jsonb(NEW)) THEN
        RETURN NEW;
    END IF;

    RAISE EXCEPTION
        'employee_lifecycle_events is append-only: % is forbidden (row id=%)',
        TG_OP, OLD.id
        USING ERRCODE = '55000';
END;
$function$;

CREATE OR REPLACE FUNCTION attendance_entries_append_only()
 RETURNS trigger
 LANGUAGE plpgsql
AS $function$
BEGIN
    IF TG_OP = 'UPDATE' AND console_person_erasing() THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'attendance_entries is append-only' USING ERRCODE = '55000';
END;
$function$;

CREATE OR REPLACE FUNCTION attendance_schedule_layer_cancel_only()
 RETURNS trigger
 LANGUAGE plpgsql
AS $function$
BEGIN
    IF TG_OP = 'UPDATE' AND console_person_erasing() THEN
        RETURN NEW;
    END IF;
    IF OLD.status <> 'ACTIVE' OR NEW.status <> 'CANCELLED'
       OR (NEW.id, NEW.org_id, NEW.scope_kind, NEW.pattern_id, NEW.effective_from, NEW.version, NEW.created_by)
          IS DISTINCT FROM (OLD.id, OLD.org_id, OLD.scope_kind, OLD.pattern_id, OLD.effective_from, OLD.version, OLD.created_by)
       OR OLD.effective_from <= (now() AT TIME ZONE 'Asia/Seoul')::date
    THEN
        RAISE EXCEPTION 'attendance schedule layer only cancels before it takes effect' USING ERRCODE = '25006';
    END IF;
    RETURN NEW;
END;
$function$;

CREATE OR REPLACE FUNCTION attendance_overtime_immutable()
 RETURNS trigger
 LANGUAGE plpgsql
AS $function$
BEGIN
    IF TG_OP = 'UPDATE' AND console_person_erasing() THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'overtime evidence is append-only' USING ERRCODE = '55000';
END $function$;

CREATE OR REPLACE FUNCTION employee_number_history_guard()
 RETURNS trigger
 LANGUAGE plpgsql
AS $function$
BEGIN
    IF TG_OP = 'UPDATE' AND console_person_erasing() THEN
        RETURN NEW;
    END IF;
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION '% rows are kept', TG_TABLE_NAME;
    END IF;
    IF TG_TABLE_NAME = 'employee_number_changes' THEN
        IF (to_jsonb(NEW) - 'undone_at') IS DISTINCT FROM (to_jsonb(OLD) - 'undone_at')
           OR OLD.undone_at IS NOT NULL THEN
            RAISE EXCEPTION 'employee_number_changes rows are immutable except undone_at, once';
        END IF;
    ELSIF (to_jsonb(NEW) - 'undone_at' - 'undone_by') IS DISTINCT FROM (to_jsonb(OLD) - 'undone_at' - 'undone_by')
          OR OLD.undone_at IS NOT NULL THEN
        RAISE EXCEPTION 'employee_renumber_batches rows are immutable except the undo, once';
    END IF;
    RETURN NEW;
END $function$;
