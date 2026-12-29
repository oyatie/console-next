-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — The function keeps its signature, owner and rights; a release that names nobody to leave gets what it got before.
SET LOCAL lock_timeout = '2s';

-- The undo of an import leaves the people in app.import_undo_left as they are.
CREATE OR REPLACE FUNCTION import_api.remove_employee_import_effects(p_org UUID,p_run UUID)
RETURNS VOID LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog SET row_security=on AS $$
DECLARE v_include TEXT := current_setting('app.include_voided',true);
 v_left UUID[] := COALESCE(NULLIF(current_setting('app.import_undo_left',true),''),'{}')::UUID[];
BEGIN
 IF p_org IS DISTINCT FROM NULLIF(current_setting('app.current_org',true),'')::UUID
 OR NOT EXISTS (SELECT 1 FROM public.data_import_runs WHERE org_id=p_org AND id=p_run
    AND entity_type='employee_hr' AND status='ROLLED_BACK' AND rollback_ledger_complete
    AND xmin=pg_catalog.pg_current_xact_id()::xid) THEN
   RAISE EXCEPTION 'import_run_not_applied' USING ERRCODE='42501';
 END IF;
 PERFORM set_config('app.include_voided','on',true);
 UPDATE public.employees e SET home_branch_id=NULL,updated_at=now()
 FROM public.import_run_effects f WHERE f.org_id=p_org AND f.run_id=p_run AND f.employee_id<>ALL(v_left) AND f.effect='home_branch_set'
   AND e.org_id=f.org_id AND e.id=f.employee_id AND e.home_branch_id=f.target_id;
 DELETE FROM public.employee_employment_profiles p USING public.import_run_effects f
 WHERE f.org_id=p_org AND f.run_id=p_run AND f.employee_id<>ALL(v_left) AND f.effect='profile_created'
   AND p.org_id=f.org_id AND p.employee_id=f.target_id;
 DELETE FROM public.employee_register_facts p USING public.import_run_effects f
 WHERE f.org_id=p_org AND f.run_id=p_run AND f.employee_id<>ALL(v_left) AND f.effect='register_fact'
   AND p.org_id=f.org_id AND p.employee_id=f.target_id;
 DELETE FROM public.employee_rrn p USING public.import_run_effects f
 WHERE f.org_id=p_org AND f.run_id=p_run AND f.employee_id<>ALL(v_left) AND f.effect='rrn_recorded'
   AND p.org_id=f.org_id AND p.employee_id=f.target_id AND p.import_run_id=p_run;
 PERFORM set_config('app.include_voided',COALESCE(v_include,''),true);
END $$;
