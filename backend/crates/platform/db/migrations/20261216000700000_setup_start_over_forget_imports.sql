-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
--
-- Rollback rehearsal (an older release on this schema): its binary never calls setup_reset_forget_imports(), and
-- data_import_rows refuses it every UPDATE and DELETE it refused before (the force-remove DELETE still passes), so it
-- runs as before. Rollback: data_import_rows_append_only() as 0090 wrote it, then
-- DROP FUNCTION setup_reset_forget_imports().
SET LOCAL lock_timeout = '2s';

-- Start over forgets the roster the employee imports staged. Each import row keeps its place (run, sheet, row, status)
-- and loses its cells, its canonical fields and its validation; the registration numbers, phones and other facts
-- staged between a preview and an apply go; every run's dry run (its planned rows and the cells typed into it) is
-- cleared, and every run not applied is failed, so none is planned or applied again from emptied rows. A rolled-back
-- run keeps its status and its report. Only the queued start-over job's own transaction, in setup, after its
-- rollbacks: an applied run is never touched.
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
     WHERE org_id = v_org AND entity_type = 'employee_hr' AND status IN ('PREVIEWED', 'DRY_RUN');
    UPDATE data_import_runs SET dry_run_summary = '{}', dry_run_decisions = '{}', updated_at = now()
     WHERE org_id = v_org AND entity_type = 'employee_hr'
       AND (dry_run_summary <> '{}' OR dry_run_decisions <> '{}');
    DELETE FROM data_import_row_identities WHERE org_id = v_org;
    DELETE FROM data_import_row_phones WHERE org_id = v_org;
    -- The facts a later release stages per run (address, personal email, register note), once that store exists.
    IF to_regclass('public.data_import_row_facts') IS NOT NULL THEN
        EXECUTE 'DELETE FROM public.data_import_row_facts WHERE org_id = $1' USING v_org;
    END IF;
    PERFORM set_config('app.import_rows_forgetting', 'on', true);
    UPDATE data_import_rows r SET raw_row = '{}', canonical_row = '{}', validation = '{}'
      FROM data_import_runs run
     WHERE r.org_id = v_org AND run.org_id = v_org AND run.id = r.run_id AND run.entity_type = 'employee_hr'
       AND (r.raw_row <> '{}' OR r.canonical_row <> '{}' OR r.validation <> '{}');
    GET DIAGNOSTICS v_forgotten = ROW_COUNT;
    PERFORM set_config('app.import_rows_forgetting', 'off', true);
    RETURN v_forgotten;
END $$;
REVOKE ALL ON FUNCTION setup_reset_forget_imports() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION setup_reset_forget_imports() TO console_rt;

-- data_import_rows stays append-only. Besides the force-remove erasure, a row may be emptied in place, and only by the
-- definer above: its owner is the current user and its flag is on, and nothing but the three payloads changes.
CREATE OR REPLACE FUNCTION data_import_rows_append_only()
RETURNS TRIGGER LANGUAGE plpgsql SET search_path = pg_catalog, pg_temp AS $$
BEGIN
    IF TG_OP = 'DELETE'
       AND current_setting('app.platform_force_remove_org', true) = 'on' THEN
        RETURN OLD;
    END IF;
    IF TG_OP = 'UPDATE'
       AND current_setting('app.import_rows_forgetting', true) = 'on'
       AND current_user = pg_get_userbyid((SELECT proowner FROM pg_catalog.pg_proc
             WHERE oid = 'public.setup_reset_forget_imports()'::regprocedure))
       AND NEW.raw_row = '{}'::jsonb AND NEW.canonical_row = '{}'::jsonb AND NEW.validation = '{}'::jsonb
       AND to_jsonb(NEW) - ARRAY['raw_row', 'canonical_row', 'validation']
         = to_jsonb(OLD) - ARRAY['raw_row', 'canonical_row', 'validation'] THEN
        RETURN NEW;
    END IF;

    RAISE EXCEPTION
        'data_import_rows is append-only: % is forbidden (row id=%)',
        TG_OP, OLD.id;
END;
$$;
