-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Loosens the payroll maker-checker rule for a decision that carries a recorded sole-holder exception; every write an older binary makes still satisfies it.
-- contract-of: 0186
-- A company with one administrator approves its own payroll run only through a governed
-- sole-holder exception (passkey step-up, acknowledgement, a review due date); the run and
-- the step keep its receipt, and only a receipt lets the decider be the submitter.
SET LOCAL lock_timeout = '2s';

ALTER TABLE payroll_draft_runs ADD COLUMN sole_holder_exception_id uuid;
ALTER TABLE payroll_draft_runs ADD CONSTRAINT payroll_draft_runs_sole_holder_exception_tenant
    FOREIGN KEY (sole_holder_exception_id, org_id) REFERENCES governed_exceptions(id, org_id) ON DELETE RESTRICT;
COMMENT ON COLUMN payroll_draft_runs.sole_holder_exception_id IS 'pd:none — governed sole-holder exception that let the submitter decide the run';

ALTER TABLE payroll_run_approval_steps ADD COLUMN sole_holder_exception_id uuid;
ALTER TABLE payroll_run_approval_steps ADD CONSTRAINT payroll_step_sole_holder_exception_tenant
    FOREIGN KEY (sole_holder_exception_id, org_id) REFERENCES governed_exceptions(id, org_id) ON DELETE RESTRICT;
CREATE UNIQUE INDEX payroll_step_sole_holder_exception_once ON payroll_run_approval_steps(sole_holder_exception_id)
    WHERE sole_holder_exception_id IS NOT NULL;
COMMENT ON COLUMN payroll_run_approval_steps.sole_holder_exception_id IS 'pd:none — governed sole-holder exception receipt for this approval step';

ALTER TABLE payroll_draft_runs DROP CONSTRAINT payroll_draft_runs_sod;
ALTER TABLE payroll_draft_runs ADD CONSTRAINT payroll_draft_runs_sod
    CHECK (decided_by IS NULL OR submitted_by IS NULL OR decided_by <> submitted_by OR sole_holder_exception_id IS NOT NULL);

CREATE OR REPLACE FUNCTION public.payroll_person_sod_guard()
RETURNS TRIGGER LANGUAGE plpgsql SET search_path = pg_catalog AS $$
BEGIN
    IF NEW.decided_by IS NOT NULL AND NEW.sole_holder_exception_id IS NULL THEN
        PERFORM public.console_require_independent_people(NEW.org_id,NEW.submitted_by,NEW.decided_by,'payroll','payroll_decide.sod_violation');
    END IF;
    RETURN NEW;
END $$;
