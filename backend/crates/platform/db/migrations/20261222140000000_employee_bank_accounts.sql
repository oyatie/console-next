-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- An employee's salary bank account, so payroll can write the bank's transfer file. The number is
-- sealed in the application with the registration-number vault's envelope cipher and tenant keys,
-- bound to the tenant and the employee; the database holds only the envelope, the key that wrapped
-- it (rotation re-seals in place) and the last four digits for display. A replaced account leaves a
-- history row with its bank and last four digits only: a replaced number is often a typo or
-- someone else's account, so nothing that could recover it is kept. A voided person's accounts go
-- with their personal data.
-- A binary from before this release never reads or writes these tables.
-- Rollback: restore employee_rrn_destroy_with_pii() as 20261215162200000 wrote it (its first two
--           DELETEs only), then DROP TABLE employee_bank_account_history, employee_bank_accounts and DROP FUNCTION
--           employee_bank_account_sole_holder_receipt().
CREATE TABLE employee_bank_accounts (
    org_id          UUID        NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    employee_id     UUID        NOT NULL,
    bank_code       TEXT        NOT NULL CHECK (bank_code ~ '^[0-9]{3}$'),
    bank_name       TEXT        NOT NULL CHECK (char_length(btrim(bank_name)) BETWEEN 1 AND 40),
    account_last4   TEXT        NOT NULL CHECK (account_last4 ~ '^[0-9]{4}$'),
    holder_name     TEXT        NOT NULL CHECK (char_length(btrim(holder_name)) BETWEEN 1 AND 100),
    ciphertext      BYTEA       NOT NULL CHECK (octet_length(ciphertext) BETWEEN 16 AND 256),
    nonce           BYTEA       NOT NULL,
    dek_wrapped     BYTEA       NOT NULL,
    dek_nonce       BYTEA       NOT NULL,
    key_version     SMALLINT    NOT NULL,
    alg_id          TEXT        NOT NULL,
    kek_id          TEXT        NOT NULL CHECK (char_length(btrim(kek_id)) BETWEEN 1 AND 128),
    msg_id          BYTEA       NOT NULL,
    commitment_tag  BYTEA       NOT NULL,
    source          TEXT        NOT NULL CHECK (source IN ('HR', 'SELF', 'IMPORT')),
    import_run_id   UUID        NULL,
    recorded_by     UUID        NOT NULL,
    recorded_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    confirmed_by    UUID        NULL,
    confirmed_at    TIMESTAMPTZ NULL,
    sole_holder_exception_id UUID NULL,
    PRIMARY KEY (org_id, employee_id),
    CONSTRAINT employee_bank_accounts_envelope_shape CHECK (
        key_version = 3
        AND octet_length(nonce) = 12
        AND octet_length(dek_nonce) = 0
        AND octet_length(dek_wrapped) = 40
        AND octet_length(msg_id) = 32
        AND octet_length(commitment_tag) = 32
        AND alg_id = 'aws-esdk-v2-aes256-gcm-hkdf-sha256-kwp'),
    CHECK ((source = 'IMPORT') = (import_run_id IS NOT NULL)),
    CHECK ((confirmed_by IS NULL) = (confirmed_at IS NULL)),
    FOREIGN KEY (employee_id, org_id) REFERENCES employees (id, org_id) ON DELETE CASCADE,
    FOREIGN KEY (recorded_by, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (confirmed_by, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT,
    CONSTRAINT employee_bank_accounts_sole_holder_exception_tenant
        FOREIGN KEY (sole_holder_exception_id, org_id) REFERENCES governed_exceptions(id, org_id) ON DELETE RESTRICT
);

-- console-gate: audited-table employee_bank_account_history
CREATE TABLE employee_bank_account_history (
    org_id          UUID        NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    id              UUID        NOT NULL DEFAULT gen_random_uuid(),
    employee_id     UUID        NOT NULL,
    bank_code       TEXT        NOT NULL CHECK (bank_code ~ '^[0-9]{3}$'),
    bank_name       TEXT        NOT NULL CHECK (char_length(btrim(bank_name)) BETWEEN 1 AND 40),
    account_last4   TEXT        NOT NULL CHECK (account_last4 ~ '^[0-9]{4}$'),
    source          TEXT        NOT NULL CHECK (source IN ('HR', 'SELF', 'IMPORT')),
    recorded_by     UUID        NOT NULL,
    recorded_at     TIMESTAMPTZ NOT NULL,
    confirmed_at    TIMESTAMPTZ NULL,
    replaced_by     UUID        NOT NULL,
    replaced_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (org_id, id),
    FOREIGN KEY (employee_id, org_id) REFERENCES employees (id, org_id) ON DELETE CASCADE,
    FOREIGN KEY (recorded_by, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (replaced_by, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT
);
CREATE INDEX employee_bank_account_history_person_idx
    ON employee_bank_account_history (org_id, employee_id, replaced_at);

ALTER TABLE employee_bank_accounts ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_bank_accounts FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON employee_bank_accounts
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);
ALTER TABLE employee_bank_account_history ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_bank_account_history FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON employee_bank_account_history
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);

REVOKE ALL ON employee_bank_accounts, employee_bank_account_history FROM PUBLIC, console_rt;
-- No DELETE: a replaced account is updated in place, and the personal-data destroy runs as its owner.
GRANT SELECT, INSERT ON employee_bank_accounts TO console_rt;
GRANT UPDATE (bank_code, bank_name, account_last4, holder_name, ciphertext, nonce, dek_wrapped,
              dek_nonce, key_version, alg_id, kek_id, msg_id, commitment_tag, source, import_run_id,
              recorded_by, recorded_at, confirmed_by, confirmed_at, sole_holder_exception_id)
    ON employee_bank_accounts TO console_rt;
GRANT SELECT, INSERT ON employee_bank_account_history TO console_rt;

-- The trigger that destroys a voided person's sealed registration number (0296) destroys their
-- salary accounts and their history too.
CREATE OR REPLACE FUNCTION employee_rrn_destroy_with_pii() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM employee_rrn r WHERE r.org_id = NEW.org_id AND r.employee_id = NEW.id;
    DELETE FROM employee_rrn_history h WHERE h.org_id = NEW.org_id AND h.employee_id = NEW.id;
    DELETE FROM employee_bank_accounts a WHERE a.org_id = NEW.org_id AND a.employee_id = NEW.id;
    DELETE FROM employee_bank_account_history b WHERE b.org_id = NEW.org_id AND b.employee_id = NEW.id;
    RETURN NEW;
END $$;

COMMENT ON TABLE employee_bank_accounts IS 'Each employee''s current salary bank account: the number sealed by the application vault, its bank and last four digits, who recorded it and whether the employee confirmed it';
COMMENT ON COLUMN employee_bank_accounts.org_id IS 'pd:none — tenant scope';
COMMENT ON COLUMN employee_bank_accounts.employee_id IS 'pd:personal — the employee; row is a natural person';
COMMENT ON COLUMN employee_bank_accounts.bank_code IS 'pd:personal — the standard three-digit code of the employee''s bank';
COMMENT ON COLUMN employee_bank_accounts.bank_name IS 'pd:personal — the bank''s name as entered beside its code';
COMMENT ON COLUMN employee_bank_accounts.account_last4 IS 'pd:personal — the last four digits of the account number, the only digits shown without a reveal';
COMMENT ON COLUMN employee_bank_accounts.holder_name IS 'pd:personal — the account holder name as the bank records it';
COMMENT ON COLUMN employee_bank_accounts.ciphertext IS 'pd:personal — the account number sealed (AES-256-GCM envelope, bound to tenant and employee)';
COMMENT ON COLUMN employee_bank_accounts.nonce IS 'pd:none — AEAD nonce';
COMMENT ON COLUMN employee_bank_accounts.dek_wrapped IS 'pd:none — the row key wrapped under the tenant key';
COMMENT ON COLUMN employee_bank_accounts.dek_nonce IS 'pd:none — empty for the key-wrap suite';
COMMENT ON COLUMN employee_bank_accounts.key_version IS 'pd:none — envelope format version';
COMMENT ON COLUMN employee_bank_accounts.alg_id IS 'pd:none — envelope algorithm suite identifier';
COMMENT ON COLUMN employee_bank_accounts.kek_id IS 'pd:none — the wrapping key identifier, for rotation';
COMMENT ON COLUMN employee_bank_accounts.msg_id IS 'pd:none — per-message key derivation salt';
COMMENT ON COLUMN employee_bank_accounts.commitment_tag IS 'pd:none — key commitment tag';
COMMENT ON COLUMN employee_bank_accounts.source IS 'pd:none — who entered it: HR, SELF (the employee) or IMPORT';
COMMENT ON COLUMN employee_bank_accounts.import_run_id IS 'pd:none — the import that recorded it, for IMPORT';
COMMENT ON COLUMN employee_bank_accounts.recorded_by IS 'pd:personal — user who recorded it';
COMMENT ON COLUMN employee_bank_accounts.recorded_at IS 'pd:none — when it was recorded';
COMMENT ON COLUMN employee_bank_accounts.confirmed_by IS 'pd:personal — the employee''s user who confirmed it';
COMMENT ON COLUMN employee_bank_accounts.confirmed_at IS 'pd:none — when the employee confirmed it';

COMMENT ON TABLE employee_bank_account_history IS 'Each replaced salary bank account: its bank and last four digits, who replaced it and when. Never the sealed number.';
COMMENT ON COLUMN employee_bank_account_history.org_id IS 'pd:none — tenant scope';
COMMENT ON COLUMN employee_bank_account_history.id IS 'pd:none — row id';
COMMENT ON COLUMN employee_bank_account_history.employee_id IS 'pd:personal — the employee; row is a natural person';
COMMENT ON COLUMN employee_bank_account_history.bank_code IS 'pd:personal — the replaced account''s bank code';
COMMENT ON COLUMN employee_bank_account_history.bank_name IS 'pd:personal — the replaced account''s bank name';
COMMENT ON COLUMN employee_bank_account_history.account_last4 IS 'pd:personal — the replaced account''s last four digits';
COMMENT ON COLUMN employee_bank_account_history.source IS 'pd:none — who had entered it: HR, SELF or IMPORT';
COMMENT ON COLUMN employee_bank_account_history.recorded_by IS 'pd:personal — user who had recorded it';
COMMENT ON COLUMN employee_bank_account_history.recorded_at IS 'pd:none — when it had been recorded';
COMMENT ON COLUMN employee_bank_account_history.confirmed_at IS 'pd:none — when the employee had confirmed it';
COMMENT ON COLUMN employee_bank_account_history.replaced_by IS 'pd:personal — user who replaced it';
COMMENT ON COLUMN employee_bank_account_history.replaced_at IS 'pd:none — when it was replaced';

-- The only Bank edit holder confirms an account they entered, for an employee with no login, on a
-- governed sole-holder exception. The account keeps that exception's id so the confirmation can be
-- traced, until the account is replaced.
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
