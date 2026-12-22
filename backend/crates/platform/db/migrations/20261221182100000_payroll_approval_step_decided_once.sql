-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — narrows the runtime role's writes to an approval step's decision columns and lets a step be decided once; payroll_run_approval_steps is new in this release (20261217020700000), so no older binary touches it, and this release's only writer, the decision, is unchanged.
SET LOCAL lock_timeout = '2s';

-- A route is append-only: its plan (round, order, role, named deciders) never changes
-- once seeded, and a step moves from PENDING to its decision once.
REVOKE UPDATE ON payroll_run_approval_steps FROM console_rt;
GRANT UPDATE (decision, decided_by, acted_as_delegate_for, decided_at, reason_code, comment)
    ON payroll_run_approval_steps TO console_rt;

CREATE FUNCTION payroll_run_approval_step_decided_once() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog, public AS $$
BEGIN
    IF OLD.decision <> 'PENDING' OR NEW.decision = 'PENDING' THEN
        RAISE EXCEPTION 'a payroll approval step is decided once, from PENDING'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER payroll_run_approval_step_decided_once
    BEFORE UPDATE ON payroll_run_approval_steps
    FOR EACH ROW EXECUTE FUNCTION payroll_run_approval_step_decided_once();
