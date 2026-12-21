-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — A trigger on payroll runs and their approval steps refuses a sole-holder receipt that is not the run's own consumed payroll exception, requested by the decider; an older binary never writes a receipt.
SET LOCAL lock_timeout = '2s';

-- The maker-checker CHECK and guard accept any receipt; the receipt they accept must be
-- the run's payroll sole-holder exception, requested by the person who decided, and spent.
CREATE FUNCTION payroll_sole_holder_receipt_guard() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog, public AS $$
DECLARE
    run uuid;
BEGIN
    IF NEW.sole_holder_exception_id IS NULL THEN
        RETURN NEW;
    END IF;
    IF TG_TABLE_NAME = 'payroll_draft_runs' THEN
        run := NEW.id;
    ELSE
        run := NEW.run_id;
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM governed_exceptions e
        WHERE e.org_id = NEW.org_id AND e.id = NEW.sole_holder_exception_id
          AND e.rule_code = 'PAYROLL_RUN_SOLE_HOLDER' AND e.subject_type = 'PAYROLL_RUN'
          AND e.subject_id = run AND e.requested_by = NEW.decided_by
          AND e.fallback_kind = 'SOLE_HOLDER' AND e.consumed_at IS NOT NULL
    ) THEN
        RAISE EXCEPTION 'a sole-holder receipt must be the run''s spent payroll exception, requested by its decider'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END $$;

CREATE TRIGGER payroll_draft_runs_sole_holder_receipt
    BEFORE INSERT OR UPDATE OF sole_holder_exception_id, decided_by ON payroll_draft_runs
    FOR EACH ROW EXECUTE FUNCTION payroll_sole_holder_receipt_guard();
CREATE TRIGGER payroll_run_approval_steps_sole_holder_receipt
    BEFORE INSERT OR UPDATE OF sole_holder_exception_id, decided_by ON payroll_run_approval_steps
    FOR EACH ROW EXECUTE FUNCTION payroll_sole_holder_receipt_guard();
