-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Adds a tenant-scoped receipt to salary accounts and a trigger that checks it and clears it on replacement; an older binary never writes the receipt, and its replacements clear it.
-- contract-of: 20261222140000000
-- The only Bank edit holder confirms an account they entered, for an employee with no login, on a
-- governed sole-holder exception. The account keeps that exception's id so the confirmation can be
-- traced, until the account is replaced.
-- Rollback: DROP TRIGGER employee_bank_accounts_sole_holder_receipt ON employee_bank_accounts;
--           DROP FUNCTION employee_bank_account_sole_holder_receipt();
--           ALTER TABLE employee_bank_accounts DROP COLUMN sole_holder_exception_id.
SET LOCAL lock_timeout = '2s';

ALTER TABLE employee_bank_accounts ADD COLUMN sole_holder_exception_id uuid;
ALTER TABLE employee_bank_accounts ADD CONSTRAINT employee_bank_accounts_sole_holder_exception_tenant
    FOREIGN KEY (sole_holder_exception_id, org_id) REFERENCES governed_exceptions(id, org_id) ON DELETE RESTRICT;
GRANT UPDATE (sole_holder_exception_id) ON employee_bank_accounts TO console_rt;
COMMENT ON COLUMN employee_bank_accounts.sole_holder_exception_id IS 'pd:none — the governed sole-holder exception the only Bank edit holder confirmed this account on';

-- A replaced account is another account: the exception confirmed the one it replaced. A receipt
-- must be this employee's spent bank-account exception, requested by whoever confirmed.
CREATE FUNCTION employee_bank_account_sole_holder_receipt() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog, public AS $$
BEGIN
    IF NEW.recorded_at IS DISTINCT FROM OLD.recorded_at THEN
        NEW.sole_holder_exception_id := NULL;
    END IF;
    IF NEW.sole_holder_exception_id IS NOT NULL
       AND NEW.sole_holder_exception_id IS DISTINCT FROM OLD.sole_holder_exception_id
       AND NOT EXISTS (
        SELECT 1 FROM governed_exceptions e
        WHERE e.org_id = NEW.org_id AND e.id = NEW.sole_holder_exception_id
          AND e.rule_code = 'BANK_ACCOUNT_SOLE_HOLDER' AND e.subject_type = 'EMPLOYEE'
          AND e.subject_id = NEW.employee_id AND e.requested_by = NEW.confirmed_by
          AND e.fallback_kind = 'SOLE_HOLDER' AND e.consumed_at IS NOT NULL
    ) THEN
        RAISE EXCEPTION 'a sole-holder receipt must be the employee''s spent bank-account exception, requested by its confirmer'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END $$;

CREATE TRIGGER employee_bank_accounts_sole_holder_receipt
    BEFORE UPDATE ON employee_bank_accounts
    FOR EACH ROW EXECUTE FUNCTION employee_bank_account_sole_holder_receipt();
