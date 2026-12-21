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
    employee_id uuid NOT NULL,
    work_date date NOT NULL,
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

CREATE FUNCTION clock_recovery_guard() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path=public,pg_temp AS $$
DECLARE actor uuid; proof uuid; payload text;
BEGIN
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
