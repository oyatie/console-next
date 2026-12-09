-- migration: expand
-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- console-gate: audited-table payroll_retro_adjustments
CREATE TABLE payroll_retro_adjustments (
    id                   UUID        NOT NULL DEFAULT gen_random_uuid(),
    org_id               UUID        NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    run_id               UUID        NOT NULL,
    employee_id          UUID        NOT NULL,
    source_period        TEXT        NOT NULL CHECK (source_period ~ '^[0-9]{4}-(0[1-9]|1[0-2])$'),
    reason               TEXT        NOT NULL CHECK (char_length(btrim(reason)) BETWEEN 1 AND 500),
    delta_base_won       BIGINT      NOT NULL DEFAULT 0,
    delta_overtime_won   BIGINT      NOT NULL DEFAULT 0,
    delta_taxable_won    BIGINT      NOT NULL DEFAULT 0,
    delta_nontaxable_won BIGINT      NOT NULL DEFAULT 0,
    created_by           UUID        NOT NULL,
    created_at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (id, org_id),
    FOREIGN KEY (run_id, org_id) REFERENCES payroll_draft_runs(id, org_id) ON DELETE CASCADE,
    FOREIGN KEY (employee_id, org_id) REFERENCES employees(id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (created_by, org_id) REFERENCES users(id, org_id) ON DELETE RESTRICT,
    CHECK (delta_base_won <> 0 OR delta_overtime_won <> 0 OR delta_taxable_won <> 0 OR delta_nontaxable_won <> 0)
);

CREATE INDEX payroll_retro_adjustments_run_emp_idx
    ON payroll_retro_adjustments (org_id, run_id, employee_id, created_at DESC);

ALTER TABLE payroll_retro_adjustments ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_retro_adjustments FORCE ROW LEVEL SECURITY;

CREATE POLICY org_isolation ON payroll_retro_adjustments
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);

REVOKE ALL ON TABLE payroll_retro_adjustments FROM PUBLIC, console_rt;
GRANT SELECT, INSERT ON payroll_retro_adjustments TO console_rt;

COMMENT ON TABLE payroll_retro_adjustments IS 'Append-only retroactive pay adjustments folded into payroll run calculation';
COMMENT ON COLUMN payroll_retro_adjustments.id IS 'pd:none -- retroactive pay adjustment identifier';
COMMENT ON COLUMN payroll_retro_adjustments.org_id IS 'pd:none -- tenant organization boundary';
COMMENT ON COLUMN payroll_retro_adjustments.run_id IS 'pd:none -- target payroll draft run identifier';
COMMENT ON COLUMN payroll_retro_adjustments.employee_id IS 'pd:personal -- employee receiving the retroactive pay adjustment';
COMMENT ON COLUMN payroll_retro_adjustments.source_period IS 'pd:none -- YYYY-MM attribution period being adjusted';
COMMENT ON COLUMN payroll_retro_adjustments.reason IS 'pd:personal -- operator reason for the retroactive adjustment';
COMMENT ON COLUMN payroll_retro_adjustments.delta_base_won IS 'pd:personal -- integer won base pay delta';
COMMENT ON COLUMN payroll_retro_adjustments.delta_overtime_won IS 'pd:personal -- integer won overtime pay delta';
COMMENT ON COLUMN payroll_retro_adjustments.delta_taxable_won IS 'pd:personal -- integer won taxable earnings delta';
COMMENT ON COLUMN payroll_retro_adjustments.delta_nontaxable_won IS 'pd:personal -- integer won non-taxable earnings delta';
COMMENT ON COLUMN payroll_retro_adjustments.created_by IS 'pd:personal -- account that recorded the adjustment';
COMMENT ON COLUMN payroll_retro_adjustments.created_at IS 'pd:none -- UTC timestamp when the adjustment was recorded';

ALTER TABLE attendance_month_closes ADD COLUMN second_attester_user_id UUID NULL;
ALTER TABLE attendance_month_closes ADD COLUMN close_guard_mode TEXT NULL CHECK (close_guard_mode IS NULL OR (close_guard_mode IN ('SECOND_PERSON', 'SOLE_HOLDER_STEP_UP', 'UNPREPARED_SELF')));
ALTER TABLE attendance_month_closes ADD COLUMN step_up_receipt_id UUID NULL;

GRANT INSERT (second_attester_user_id, close_guard_mode, step_up_receipt_id) ON public.attendance_month_closes TO console_rt;

COMMENT ON COLUMN attendance_month_closes.second_attester_user_id IS 'pd:personal -- distinct second authorized reviewer who attested month close';
COMMENT ON COLUMN attendance_month_closes.close_guard_mode IS 'pd:none -- preventive close gate resolution mode';
COMMENT ON COLUMN attendance_month_closes.step_up_receipt_id IS 'pd:none -- passkey step-up ceremony identifier for sole-holder close receipt';

ALTER TABLE payroll_line_calculations ADD COLUMN retro_adjustment_won BIGINT NULL;
ALTER TABLE payroll_line_calculations ADD COLUMN wage_source_kind TEXT NULL CHECK (wage_source_kind IS NULL OR (wage_source_kind IN ('WAGE_SOURCE_OVERRIDE', 'CONTRACT_TERMS', 'IMPORT_LEDGER')));

GRANT INSERT (retro_adjustment_won, wage_source_kind) ON public.payroll_line_calculations TO console_rt;

COMMENT ON COLUMN payroll_line_calculations.retro_adjustment_won IS 'pd:personal -- net integer won retroactive adjustment folded into this calculation version';
COMMENT ON COLUMN payroll_line_calculations.wage_source_kind IS 'pd:none -- provenance of base wage figures used for calculation';
