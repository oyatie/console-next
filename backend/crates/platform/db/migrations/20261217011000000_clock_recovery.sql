-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — enforce the OPERATOR_RECOVERY passkey assertions from 0254 on request and independent approval.
-- contract-of: 0254
-- Older applications do not read or write this ledger.
SET LOCAL lock_timeout = '2s';

-- Only the production recovery job may produce a preview or commit an application.
-- The platform API can request and approve. No attendance payload is staged here.
-- console-gate: audited-table clock_recovery_requests
CREATE TABLE clock_recovery_requests (
    org_id uuid NOT NULL DEFAULT '00000000-0000-0000-0000-00000000face' REFERENCES organizations(id)
        CHECK (org_id='00000000-0000-0000-0000-00000000face'),
    id uuid PRIMARY KEY,
    target_org_id uuid NOT NULL CHECK (target_org_id <> org_id),
    employee_id uuid,
    work_date date,
    CHECK ((employee_id IS NULL) = (work_date IS NULL)),
    requested_by uuid NOT NULL,
    open_assertion uuid UNIQUE NOT NULL,
    opened_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    review_hash text CHECK (review_hash ~ '^[0-9a-f]{64}$'),
    missing_events integer CHECK (missing_events > 0),
    preview_lines integer CHECK (preview_lines >= 0),
    reviewed_at timestamptz,
    approved_by uuid CHECK (approved_by <> requested_by),
    approve_assertion uuid UNIQUE,
    approved_at timestamptz,
    applied_at timestamptz,
    invalidated_lines integer CHECK (invalidated_lines >= 0),
    CHECK ((review_hash IS NULL) = (missing_events IS NULL) AND (review_hash IS NULL) = (reviewed_at IS NULL)),
    CHECK ((review_hash IS NULL) = (preview_lines IS NULL)),
    CHECK (invalidated_lines IS NULL OR invalidated_lines = preview_lines),
    CHECK ((approved_by IS NULL) = (approve_assertion IS NULL) AND (approved_by IS NULL) = (approved_at IS NULL)),
    CHECK (approved_at IS NULL OR reviewed_at IS NOT NULL),
    CHECK (applied_at IS NULL OR approved_at IS NOT NULL),
    CHECK ((applied_at IS NULL) = (invalidated_lines IS NULL))
);
ALTER TABLE clock_recovery_requests ENABLE ROW LEVEL SECURITY;
ALTER TABLE clock_recovery_requests FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON clock_recovery_requests
  USING (org_id = nullif(current_setting('app.current_org',true),'')::uuid)
  WITH CHECK (org_id = nullif(current_setting('app.current_org',true),'')::uuid);
REVOKE ALL ON clock_recovery_requests FROM PUBLIC, console_rt;
GRANT SELECT, INSERT(id,target_org_id,employee_id,work_date,requested_by,open_assertion),
    UPDATE(approved_by,approve_assertion) ON clock_recovery_requests TO console_rt;

-- An independent owner provisions one verified person, account and passkey per
-- grant. Operator enrollment and invitations cannot issue recovery authority.
CREATE TABLE clock_recovery_grants (
    org_id uuid NOT NULL DEFAULT '00000000-0000-0000-0000-00000000face' REFERENCES organizations(id)
        CHECK (org_id='00000000-0000-0000-0000-00000000face'),
    person_ref uuid PRIMARY KEY,
    user_id uuid UNIQUE NOT NULL,
    credential_row_id uuid UNIQUE NOT NULL,
    expires_at timestamptz NOT NULL
);
ALTER TABLE clock_recovery_grants ENABLE ROW LEVEL SECURITY;
ALTER TABLE clock_recovery_grants FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON clock_recovery_grants
  USING (org_id = nullif(current_setting('app.current_org',true),'')::uuid)
  WITH CHECK (org_id = nullif(current_setting('app.current_org',true),'')::uuid);
REVOKE ALL ON clock_recovery_grants FROM PUBLIC, console_rt;
GRANT SELECT ON clock_recovery_grants TO console_rt;
COMMENT ON COLUMN clock_recovery_grants.org_id IS 'pd:none — platform scope';
COMMENT ON COLUMN clock_recovery_grants.person_ref IS 'pd:personal — independent operator registry reference';
COMMENT ON COLUMN clock_recovery_grants.user_id IS 'pd:personal — authorized operator';
COMMENT ON COLUMN clock_recovery_grants.credential_row_id IS 'pd:none — verified credential row';
COMMENT ON COLUMN clock_recovery_grants.expires_at IS 'pd:none — owner-defined grant expiry';

CREATE FUNCTION clock_recovery_guard() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path=public,pg_temp AS $$
DECLARE actor uuid; proof uuid; payload text;
BEGIN
    -- Destruction may erase scope only. The request identity, proofs and
    -- aggregate recovery receipts cannot be modified by this transition.
    IF TG_OP='UPDATE' AND pg_trigger_depth()>1 AND NEW.employee_id IS NULL AND NEW.work_date IS NULL
       AND (to_jsonb(OLD) - 'employee_id' - 'work_date') = (to_jsonb(NEW) - 'employee_id' - 'work_date')
    THEN RETURN NEW; END IF;
    -- Lock the real tenant and employee. Destruction either wins first and
    -- blocks admission, or waits and redacts this request before it commits.
    PERFORM set_config('app.current_org',NEW.target_org_id::text,true);
    PERFORM e.id FROM organizations o JOIN employees e ON e.org_id=o.id
      WHERE o.id=NEW.target_org_id AND o.status='ACTIVE' AND e.id=NEW.employee_id
        AND e.pii_destroyed_at IS NULL AND e.employment_status <> 'VOIDED'
      FOR SHARE OF o,e;
    IF NOT FOUND OR NEW.work_date IS NULL THEN
        RAISE EXCEPTION 'recovery scope unavailable' USING ERRCODE='42501';
    END IF;
    PERFORM set_config('app.current_org',NEW.org_id::text,true);
    -- Recheck the exact credential and account under lock on every transition,
    -- including preview and the final write in the host's restore transaction.
    FOR actor, proof IN SELECT * FROM (VALUES (NEW.requested_by,NEW.open_assertion),
        (NEW.approved_by,NEW.approve_assertion)) AS operators(id,ceremony) WHERE id IS NOT NULL
    LOOP
        PERFORM g.person_ref FROM clock_recovery_grants g
          JOIN users u ON u.id=g.user_id AND u.org_id=g.org_id
          JOIN auth_webauthn_credentials c ON c.id=g.credential_row_id AND c.user_id=u.id AND c.org_id=u.org_id
          JOIN step_up_assertions s ON s.user_id=u.id AND s.credential_row_id=c.id AND s.org_id=u.org_id
          WHERE g.org_id=NEW.org_id AND g.user_id=actor AND g.expires_at>clock_timestamp()
            AND s.ceremony_id=proof AND u.is_active AND 'SUPER_ADMIN'=ANY(u.roles)
          FOR SHARE OF g,u,c;
        IF NOT FOUND THEN RAISE EXCEPTION 'independent operator grant required' USING ERRCODE='42501'; END IF;
    END LOOP;
    IF TG_OP='INSERT' THEN
        actor:=NEW.requested_by; proof:=NEW.open_assertion;
        payload:='open:'||NEW.employee_id||':'||to_char(NEW.work_date,'YYYY-MM-DD');
        IF NEW.review_hash IS NOT NULL OR NEW.approved_by IS NOT NULL THEN
            RAISE EXCEPTION 'unexpected recovery evidence';
        END IF;
    ELSE
        IF (NEW.id,NEW.org_id,NEW.target_org_id,NEW.employee_id,NEW.work_date,NEW.requested_by,NEW.open_assertion,NEW.opened_at)
            IS DISTINCT FROM (OLD.id,OLD.org_id,OLD.target_org_id,OLD.employee_id,OLD.work_date,OLD.requested_by,OLD.open_assertion,OLD.opened_at)
            OR OLD.applied_at IS NOT NULL OR clock_timestamp() >= OLD.opened_at + interval '24 hours' THEN
            RAISE EXCEPTION 'immutable or expired clock recovery';
        END IF;
        IF OLD.review_hash IS NULL AND NEW.review_hash IS NOT NULL AND NEW.approved_by IS NULL THEN
            RETURN NEW;
        END IF;
        IF (NEW.review_hash,NEW.missing_events,NEW.preview_lines,NEW.reviewed_at) IS DISTINCT FROM
           (OLD.review_hash,OLD.missing_events,OLD.preview_lines,OLD.reviewed_at) THEN
            RAISE EXCEPTION 'immutable clock recovery preview';
        END IF;
        IF OLD.approved_at IS NOT NULL THEN
            IF (NEW.approved_by,NEW.approved_at,NEW.approve_assertion) IS DISTINCT FROM
               (OLD.approved_by,OLD.approved_at,OLD.approve_assertion) OR NEW.applied_at IS NULL
               OR clock_timestamp() >= OLD.approved_at + interval '15 minutes' THEN
                RAISE EXCEPTION 'invalid recovery application';
            END IF;
            RETURN NEW;
        END IF;
        actor:=NEW.approved_by; proof:=NEW.approve_assertion;
        payload:='approve:'||OLD.review_hash;
        NEW.approved_at:=clock_timestamp();
        IF NEW.applied_at IS NOT NULL OR actor=OLD.requested_by OR EXISTS (
            SELECT 1 FROM step_up_assertions a JOIN step_up_assertions b USING (credential_row_id)
            WHERE a.ceremony_id=OLD.open_assertion AND b.ceremony_id=proof
        ) THEN RAISE EXCEPTION 'second recovery operator required'; END IF;
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM step_up_assertions s JOIN users u ON u.id=s.user_id
        JOIN auth_webauthn_credentials c ON c.id=s.credential_row_id AND c.user_id=u.id
        WHERE s.ceremony_id=proof AND s.user_id=actor AND u.is_active AND u.org_id=NEW.org_id
          AND 'SUPER_ADMIN'=ANY(u.roles) AND s.org_id=u.org_id AND s.user_verified
          AND s.action_kind='OPERATOR_RECOVERY' AND s.object_id=NEW.id
          AND s.asserted_at BETWEEN clock_timestamp()-interval '5 minutes' AND clock_timestamp()
          AND s.payload_hash=encode(digest('clock_recovery:'||NEW.target_org_id||':'||NEW.id||':'||payload,'sha256'),'hex')
    ) THEN RAISE EXCEPTION 'bound operator proof required' USING ERRCODE='42501'; END IF;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION clock_recovery_guard() FROM PUBLIC;
CREATE TRIGGER clock_recovery_guard BEFORE INSERT OR UPDATE ON clock_recovery_requests
    FOR EACH ROW EXECUTE FUNCTION clock_recovery_guard();
COMMENT ON COLUMN clock_recovery_requests.org_id IS 'pd:none — clock recovery org_id';
COMMENT ON COLUMN clock_recovery_requests.id IS 'pd:none — clock recovery id';
COMMENT ON COLUMN clock_recovery_requests.target_org_id IS 'pd:none — clock recovery target_org_id';
COMMENT ON COLUMN clock_recovery_requests.employee_id IS 'pd:personal — clock recovery employee_id';
COMMENT ON COLUMN clock_recovery_requests.work_date IS 'pd:personal — clock recovery work_date';
COMMENT ON COLUMN clock_recovery_requests.requested_by IS 'pd:personal — clock recovery requested_by';
COMMENT ON COLUMN clock_recovery_requests.open_assertion IS 'pd:none — clock recovery open_assertion';
COMMENT ON COLUMN clock_recovery_requests.opened_at IS 'pd:none — clock recovery opened_at';
COMMENT ON COLUMN clock_recovery_requests.review_hash IS 'pd:none — clock recovery review_hash';
COMMENT ON COLUMN clock_recovery_requests.missing_events IS 'pd:none — clock recovery missing_events';
COMMENT ON COLUMN clock_recovery_requests.preview_lines IS 'pd:none — number of draft payroll lines affected at preview';
COMMENT ON COLUMN clock_recovery_requests.reviewed_at IS 'pd:none — clock recovery reviewed_at';
COMMENT ON COLUMN clock_recovery_requests.approved_by IS 'pd:personal — clock recovery approved_by';
COMMENT ON COLUMN clock_recovery_requests.approve_assertion IS 'pd:none — clock recovery approve_assertion';
COMMENT ON COLUMN clock_recovery_requests.approved_at IS 'pd:none — clock recovery approved_at';
COMMENT ON COLUMN clock_recovery_requests.applied_at IS 'pd:none — clock recovery applied_at';
COMMENT ON COLUMN clock_recovery_requests.invalidated_lines IS 'pd:none — clock recovery invalidated_lines';

-- Removing the tenant or destroying a worker also clears the temporary
-- employee/day lookup in the platform partition, leaving the audit trail.
CREATE FUNCTION erase_clock_recovery_scope() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path=public,pg_temp AS $$
DECLARE prior_org text := current_setting('app.current_org', true);
BEGIN
    PERFORM set_config('app.current_org','00000000-0000-0000-0000-00000000face',true);
    UPDATE clock_recovery_requests SET employee_id=NULL,work_date=NULL
      WHERE target_org_id=OLD.org_id AND employee_id=OLD.id;
    PERFORM set_config('app.current_org',coalesce(prior_org,''),true);
    RETURN OLD;
END $$;
REVOKE ALL ON FUNCTION erase_clock_recovery_scope() FROM PUBLIC;
CREATE TRIGGER erase_clock_recovery_employee AFTER UPDATE OF pii_destroyed_at ON employees
    FOR EACH ROW WHEN (NEW.pii_destroyed_at IS NOT NULL AND OLD.pii_destroyed_at IS NULL)
    EXECUTE FUNCTION erase_clock_recovery_scope();
CREATE TRIGGER erase_clock_recovery_tenant AFTER DELETE ON employees
    FOR EACH ROW EXECUTE FUNCTION erase_clock_recovery_scope();

-- The same owner and command marker used by the payroll erase path are both
-- mandatory. Ordinary DELETE and every UPDATE remain forbidden.
DROP TRIGGER trg_payroll_attendance_material_refs_append_only ON payroll_attendance_material_refs;
CREATE TRIGGER trg_payroll_attendance_material_refs_append_only
    BEFORE UPDATE OR DELETE ON payroll_attendance_material_refs
    FOR EACH ROW EXECUTE FUNCTION payroll_history_immutable_except_tenant_erase();
DROP TRIGGER trg_employee_attendance_records_append_only ON employee_attendance_records;
CREATE TRIGGER trg_employee_attendance_records_append_only
    BEFORE UPDATE OR DELETE ON employee_attendance_records
    FOR EACH ROW EXECUTE FUNCTION payroll_history_immutable_except_tenant_erase();
