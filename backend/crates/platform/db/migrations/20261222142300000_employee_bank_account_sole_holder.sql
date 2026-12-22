-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — the trigger that checks a salary account's sole-holder receipt and clears it on replacement; the table is new in this release, so no older binary writes it.
-- Rollback: DROP TRIGGER employee_bank_accounts_sole_holder_receipt ON employee_bank_accounts;
--           DROP FUNCTION employee_bank_account_sole_holder_receipt().
SET LOCAL lock_timeout = '2s';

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
