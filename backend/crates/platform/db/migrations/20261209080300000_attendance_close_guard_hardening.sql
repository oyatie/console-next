-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Harden attendance month-close guard with second-person attestation ledger, uniqueness, FKs, and DB-level invariants.
-- contract-of: 20261209080200000
SET LOCAL lock_timeout = '2s';

-- console-gate: audited-table attendance_close_attestations
CREATE TABLE attendance_close_attestations (
    id                UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    org_id            UUID        NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    month             DATE        NOT NULL CHECK (date_trunc('month', month)::date = month),
    branch_id         UUID        NULL,
    attested_by       UUID        NOT NULL,
    state_digest      TEXT        NOT NULL CHECK (state_digest ~ '^[a-f0-9]{64}$'),
    attested_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at        TIMESTAMPTZ NOT NULL CHECK (expires_at > attested_at),
    consumed_at       TIMESTAMPTZ NULL,
    consumed_by       UUID        NULL,
    consumed_close_id UUID        NULL,
    UNIQUE (id, org_id),
    FOREIGN KEY (branch_id, org_id) REFERENCES branches(id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (attested_by, org_id) REFERENCES users(id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (consumed_by, org_id) REFERENCES users(id, org_id) ON DELETE RESTRICT,
    CONSTRAINT attendance_close_attestations_distinct_consumer CHECK (
        consumed_by IS NULL OR consumed_by <> attested_by
    ),
    CONSTRAINT attendance_close_attestations_consumed_pair CHECK (
        (consumed_at IS NULL AND consumed_by IS NULL AND consumed_close_id IS NULL)
        OR (consumed_at IS NOT NULL AND consumed_by IS NOT NULL AND consumed_close_id IS NOT NULL)
    )
);

CREATE INDEX attendance_close_attestations_lookup_idx
    ON attendance_close_attestations (org_id, month, branch_id, state_digest, attested_at DESC)
    WHERE consumed_at IS NULL;

CREATE OR REPLACE FUNCTION attendance_close_attestations_consume_once()
RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.consumed_at IS NOT NULL THEN
        RAISE EXCEPTION 'attendance close attestation % is already consumed', OLD.id
            USING ERRCODE = '25006';
    END IF;
    IF NEW.consumed_at IS NULL
        OR NEW.consumed_by IS NULL
        OR NEW.consumed_close_id IS NULL
        OR NEW.id IS DISTINCT FROM OLD.id
        OR NEW.org_id IS DISTINCT FROM OLD.org_id
        OR NEW.month IS DISTINCT FROM OLD.month
        OR NEW.branch_id IS DISTINCT FROM OLD.branch_id
        OR NEW.attested_by IS DISTINCT FROM OLD.attested_by
        OR NEW.state_digest IS DISTINCT FROM OLD.state_digest
        OR NEW.attested_at IS DISTINCT FROM OLD.attested_at
        OR NEW.expires_at IS DISTINCT FROM OLD.expires_at
    THEN
        RAISE EXCEPTION 'attendance close attestations only permit one-shot consumption'
            USING ERRCODE = '25006';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER trg_attendance_close_attestations_consume_once
    BEFORE UPDATE ON attendance_close_attestations
    FOR EACH ROW EXECUTE FUNCTION attendance_close_attestations_consume_once();

CREATE TRIGGER trg_attendance_close_attestations_org_immutable
    BEFORE UPDATE ON attendance_close_attestations
    FOR EACH ROW EXECUTE FUNCTION enforce_org_id_immutable();

ALTER TABLE attendance_close_attestations ENABLE ROW LEVEL SECURITY;
ALTER TABLE attendance_close_attestations FORCE ROW LEVEL SECURITY;

CREATE POLICY org_isolation ON attendance_close_attestations
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);

REVOKE ALL ON public.attendance_close_attestations FROM PUBLIC, console_rt;
GRANT SELECT, INSERT, UPDATE ON public.attendance_close_attestations TO console_rt;

COMMENT ON TABLE attendance_close_attestations IS 'State-digest-bound second-person attestations authorizing attendance month closes';
COMMENT ON COLUMN attendance_close_attestations.id IS 'pd:none -- attestation record identifier';
COMMENT ON COLUMN attendance_close_attestations.org_id IS 'pd:none -- tenant organization boundary';
COMMENT ON COLUMN attendance_close_attestations.month IS 'pd:none -- first day of the attendance month covered by the attestation';
COMMENT ON COLUMN attendance_close_attestations.branch_id IS 'pd:none -- branch scope identifier or NULL for org-wide close';
COMMENT ON COLUMN attendance_close_attestations.attested_by IS 'pd:personal -- authenticated second close-holder who recorded the attestation';
COMMENT ON COLUMN attendance_close_attestations.state_digest IS 'pd:none -- SHA-256 hex digest of close-relevant attendance records at attestation time';
COMMENT ON COLUMN attendance_close_attestations.attested_at IS 'pd:none -- UTC timestamp when the attestation was recorded';
COMMENT ON COLUMN attendance_close_attestations.expires_at IS 'pd:none -- UTC timestamp after which the attestation is no longer valid';
COMMENT ON COLUMN attendance_close_attestations.consumed_at IS 'pd:none -- UTC timestamp when the attestation was consumed by a month close';
COMMENT ON COLUMN attendance_close_attestations.consumed_by IS 'pd:personal -- account that consumed the attestation to commit the close';
COMMENT ON COLUMN attendance_close_attestations.consumed_close_id IS 'pd:none -- logical reference to attendance_month_closes.id that consumed this attestation';

ALTER TABLE attendance_month_closes ADD COLUMN second_attestation_id UUID NULL;
COMMENT ON COLUMN attendance_month_closes.second_attestation_id IS 'pd:none -- consumed second-person close attestation identifier';
GRANT INSERT (second_attestation_id) ON public.attendance_month_closes TO console_rt;

CREATE UNIQUE INDEX attendance_month_closes_step_up_receipt_uniq
    ON attendance_month_closes (step_up_receipt_id)
    WHERE step_up_receipt_id IS NOT NULL;

CREATE UNIQUE INDEX attendance_month_closes_second_attestation_uniq
    ON attendance_month_closes (second_attestation_id)
    WHERE second_attestation_id IS NOT NULL;

ALTER TABLE attendance_month_closes
    ADD CONSTRAINT attendance_month_closes_second_attester_fk
        FOREIGN KEY (second_attester_user_id, org_id) REFERENCES users(id, org_id) ON DELETE RESTRICT NOT VALID;
ALTER TABLE attendance_month_closes VALIDATE CONSTRAINT attendance_month_closes_second_attester_fk;

ALTER TABLE attendance_month_closes
    ADD CONSTRAINT attendance_month_closes_second_attestation_fk
        FOREIGN KEY (second_attestation_id, org_id) REFERENCES attendance_close_attestations(id, org_id) ON DELETE RESTRICT NOT VALID;
ALTER TABLE attendance_month_closes VALIDATE CONSTRAINT attendance_month_closes_second_attestation_fk;

ALTER TABLE attendance_month_closes
    ADD CONSTRAINT attendance_month_closes_step_up_receipt_fk
        FOREIGN KEY (step_up_receipt_id, org_id) REFERENCES step_up_assertions(ceremony_id, org_id) ON DELETE RESTRICT NOT VALID;
ALTER TABLE attendance_month_closes VALIDATE CONSTRAINT attendance_month_closes_step_up_receipt_fk;

ALTER TABLE attendance_month_closes
    ADD CONSTRAINT attendance_month_closes_distinct_second_attester
        CHECK (second_attester_user_id IS NULL OR second_attester_user_id <> attested_by) NOT VALID;
ALTER TABLE attendance_month_closes VALIDATE CONSTRAINT attendance_month_closes_distinct_second_attester;

ALTER TABLE attendance_month_closes
    ADD CONSTRAINT attendance_month_closes_second_person_complete
        CHECK (close_guard_mode IS DISTINCT FROM 'SECOND_PERSON' OR (second_attester_user_id IS NOT NULL AND second_attestation_id IS NOT NULL)) NOT VALID;
ALTER TABLE attendance_month_closes VALIDATE CONSTRAINT attendance_month_closes_second_person_complete;

ALTER TABLE attendance_month_closes
    ADD CONSTRAINT attendance_month_closes_sole_holder_step_up_complete
        CHECK (close_guard_mode IS DISTINCT FROM 'SOLE_HOLDER_STEP_UP' OR step_up_receipt_id IS NOT NULL) NOT VALID;
ALTER TABLE attendance_month_closes VALIDATE CONSTRAINT attendance_month_closes_sole_holder_step_up_complete;
