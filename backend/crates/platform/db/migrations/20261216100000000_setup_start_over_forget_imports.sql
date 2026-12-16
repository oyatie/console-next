-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
--
-- Rollback rehearsal (an older release on this schema): its binary never calls setup_reset_forget_imports(), and
-- data_import_rows and the employee import run guard refuse it every write they refused before (the force-remove
-- DELETE still passes), so it runs as before. Rollback: data_import_rows_append_only() as 0090 wrote it and
-- leave_api.employee_import_run_writer_guard() as 20261023061209000 wrote it, then
-- DROP FUNCTION setup_reset_forget_imports().
SET LOCAL lock_timeout = '2s';

-- Start over leaves the tenant's import history its run ids, statuses, timestamps and counts, and nothing a file or a
-- person typed. Each import row keeps its run, row number and status, and loses its cells, canonical fields,
-- validation, sheet name and file position; the registration numbers, phones and facts staged between a preview and
-- an apply go; each run loses its file name, column mapping, dry run, report detail (companies, skipped rows), job
-- detail and rollback note; an update's former values and the reconcile and sign-off notes go; and every run not
-- applied is failed, so none is planned or applied again from emptied rows. Only the queued start-over job's own
-- transaction, in setup, after its rollbacks: an employee import still applied is never touched.
CREATE FUNCTION setup_reset_forget_imports() RETURNS INTEGER
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    v_org UUID := NULLIF(current_setting('app.current_org', true), '')::uuid;
    v_forgotten INTEGER;
BEGIN
    IF v_org IS NULL OR NOT EXISTS (SELECT 1 FROM tenant_phase WHERE org_id = v_org AND phase = 'SETUP') THEN
        RAISE EXCEPTION 'imports are forgotten only while the tenant sets up';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM setup_resets WHERE org_id = v_org AND state = 'queued'
                     AND id::text = NULLIF(current_setting('app.setup_reset_job', true), '')) THEN
        RAISE EXCEPTION 'imports are forgotten only by the queued start-over job';
    END IF;
    IF EXISTS (SELECT 1 FROM data_import_runs
                WHERE org_id = v_org AND entity_type = 'employee_hr' AND status = 'APPLIED') THEN
        RAISE EXCEPTION 'an applied import keeps its rows; roll it back first';
    END IF;
    UPDATE data_import_runs SET status = 'FAILED', dry_run_digest = NULL, updated_at = now()
     WHERE org_id = v_org AND status IN ('PREVIEWED', 'DRY_RUN');
    DELETE FROM data_import_row_identities WHERE org_id = v_org;
    DELETE FROM data_import_row_phones WHERE org_id = v_org;
    DELETE FROM data_import_row_facts WHERE org_id = v_org;
    PERFORM set_config('app.import_rows_forgetting', 'on', true);
    UPDATE data_import_runs SET
        source_filename = '-', mapping_profile = '{}', dry_run_summary = '{}', dry_run_decisions = '{}',
        apply_summary = COALESCE((SELECT jsonb_object_agg(e.key, e.value) FROM jsonb_each(apply_summary) e
                                   WHERE jsonb_typeof(e.value) = 'number'), '{}')
                        || CASE WHEN apply_summary ? 'companies' THEN '{"companies": []}'::jsonb ELSE '{}' END,
        apply_job = (SELECT jsonb_object_agg(e.key, e.value) FROM jsonb_each(apply_job) e
                      WHERE e.key = 'state' OR jsonb_typeof(e.value) = 'number'),
        rollback_job = (SELECT jsonb_object_agg(e.key, e.value) FROM jsonb_each(rollback_job) e
                         WHERE e.key = 'state' OR jsonb_typeof(e.value) = 'number'),
        rollback_note = NULL, updated_at = now()
     WHERE org_id = v_org;
    UPDATE data_import_rows SET raw_row = '{}', canonical_row = '{}', validation = '{}',
           source_sheet = '-', source_key = 'forgotten:' || id::text
     WHERE org_id = v_org AND source_key <> 'forgotten:' || id::text;
    GET DIAGNOSTICS v_forgotten = ROW_COUNT;
    UPDATE import_run_row_snapshots SET source_key = 'forgotten',
           before = CASE WHEN before IS NULL THEN NULL ELSE '{}'::jsonb END
     WHERE org_id = v_org;
    UPDATE import_reconcile_checks SET note = NULL, source_key = 'forgotten:' || gen_random_uuid()::text
     WHERE org_id = v_org AND source_key NOT LIKE 'forgotten:%';
    UPDATE import_signoffs SET note = NULL WHERE org_id = v_org AND note IS NOT NULL;
    PERFORM set_config('app.import_rows_forgetting', 'off', true);
    RETURN v_forgotten;
END $$;
REVOKE ALL ON FUNCTION setup_reset_forget_imports() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION setup_reset_forget_imports() TO console_rt;

-- Whether this write is the start-over definer's own forgetting: its owner is the current user and its flag is on.
CREATE FUNCTION setup_reset_forgetting() RETURNS BOOLEAN
LANGUAGE sql STABLE SET search_path = pg_catalog, pg_temp AS $$
    SELECT current_setting('app.import_rows_forgetting', true) = 'on'
       AND current_user = pg_get_userbyid((SELECT p.proowner FROM pg_catalog.pg_proc p
             WHERE p.oid = 'public.setup_reset_forget_imports()'::regprocedure))
$$;

-- data_import_rows stays append-only. Besides the force-remove erasure, a row may be emptied in place, and only by the
-- start-over definer: nothing but its payloads, sheet name and file position changes, to the forgotten shape.
CREATE OR REPLACE FUNCTION data_import_rows_append_only()
RETURNS TRIGGER LANGUAGE plpgsql SET search_path = pg_catalog, pg_temp AS $$
BEGIN
    IF TG_OP = 'DELETE'
       AND current_setting('app.platform_force_remove_org', true) = 'on' THEN
        RETURN OLD;
    END IF;
    IF TG_OP = 'UPDATE' AND public.setup_reset_forgetting()
       AND NEW.raw_row = '{}'::jsonb AND NEW.canonical_row = '{}'::jsonb AND NEW.validation = '{}'::jsonb
       AND NEW.source_sheet = '-' AND NEW.source_key = 'forgotten:' || OLD.id::text
       AND to_jsonb(NEW) - ARRAY['raw_row', 'canonical_row', 'validation', 'source_sheet', 'source_key']
         = to_jsonb(OLD) - ARRAY['raw_row', 'canonical_row', 'validation', 'source_sheet', 'source_key'] THEN
        RETURN NEW;
    END IF;

    RAISE EXCEPTION
        'data_import_rows is append-only: % is forbidden (row id=%)',
        TG_OP, OLD.id;
END;
$$;

-- The employee import run guard, as 20261023061209000 wrote it, lets the start-over definer forget a run's typed
-- content and nothing else.
CREATE OR REPLACE FUNCTION leave_api.employee_import_run_writer_guard()
RETURNS TRIGGER LANGUAGE plpgsql SET search_path = pg_catalog AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND NEW.entity_type IS DISTINCT FROM OLD.entity_type THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'data_import_run.entity_type_immutable';
    END IF;
    -- The start-over definer forgets what a file or a person typed: the run's file name, mapping, dry run, report
    -- detail, job detail and rollback note; its status, actors, timestamps and counts stay as they were.
    IF TG_OP = 'UPDATE' AND public.setup_reset_forgetting()
       AND (pg_catalog.to_jsonb(NEW) - ARRAY[
            'source_filename','mapping_profile','dry_run_summary','dry_run_decisions','apply_summary',
            'apply_job','rollback_job','rollback_note','updated_at'
          ]::TEXT[]) = (pg_catalog.to_jsonb(OLD) - ARRAY[
            'source_filename','mapping_profile','dry_run_summary','dry_run_decisions','apply_summary',
            'apply_job','rollback_job','rollback_note','updated_at'
          ]::TEXT[]) THEN
        RETURN NEW;
    END IF;
    IF current_user <> 'console_leave_definer' THEN
        IF TG_OP = 'INSERT' AND NEW.entity_type = 'employee_hr' AND (
            NEW.status IN ('APPLIED','ROLLED_BACK')
            OR NEW.apply_summary IS DISTINCT FROM '{}'::JSONB
            OR NEW.applied_by IS NOT NULL
            OR NEW.applied_at IS NOT NULL
        ) THEN
            RAISE EXCEPTION USING ERRCODE = '42501', MESSAGE = 'employee_import_run.command_required';
        ELSIF TG_OP = 'UPDATE'
           AND (OLD.entity_type = 'employee_hr' OR NEW.entity_type = 'employee_hr')
           AND (
                ((OLD.status = 'APPLIED' OR NEW.status = 'APPLIED')
                    AND NEW.status IS DISTINCT FROM OLD.status)
                OR NEW.apply_summary IS DISTINCT FROM OLD.apply_summary
                OR NEW.applied_by IS DISTINCT FROM OLD.applied_by
                OR NEW.applied_at IS DISTINCT FROM OLD.applied_at
           ) THEN
            IF current_user <> 'console_rt'
               OR OLD.entity_type <> 'employee_hr'
               OR NEW.entity_type <> 'employee_hr'
               OR OLD.status <> 'DRY_RUN'
               OR NEW.status <> 'APPLIED'
               OR NEW.applied_by IS NULL
               OR NEW.applied_at IS NULL
               OR (pg_catalog.to_jsonb(NEW) - ARRAY[
                    'status','apply_summary','applied_by','applied_at','updated_at'
                  ]::TEXT[]) IS DISTINCT FROM
                  (pg_catalog.to_jsonb(OLD) - ARRAY[
                    'status','apply_summary','applied_by','applied_at','updated_at'
                  ]::TEXT[]) THEN
                RAISE EXCEPTION USING ERRCODE = '42501', MESSAGE = 'employee_import_run.command_required';
            END IF;
        END IF;
    END IF;
    IF current_user <> 'console_leave_definer' AND TG_OP = 'UPDATE'
       AND NEW.entity_type = 'employee_hr' AND (
         NEW.rolled_back_by IS DISTINCT FROM OLD.rolled_back_by OR
         NEW.rolled_back_at IS DISTINCT FROM OLD.rolled_back_at OR
         NEW.rollback_requested_by IS DISTINCT FROM OLD.rollback_requested_by OR
         NEW.rollback_requested_at IS DISTINCT FROM OLD.rollback_requested_at OR
         NEW.rollback_reason_code IS DISTINCT FROM OLD.rollback_reason_code OR
         NEW.rollback_note IS DISTINCT FROM OLD.rollback_note) THEN
      RAISE EXCEPTION 'employee_import_run.command_required' USING ERRCODE='42501';
    END IF;
    RETURN NEW;
END;
$$;
ALTER FUNCTION leave_api.employee_import_run_writer_guard() OWNER TO console_leave_definer;
