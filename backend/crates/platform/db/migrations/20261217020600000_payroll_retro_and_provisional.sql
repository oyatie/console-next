-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- console-gate: audited-table payroll_retro_adjustments
CREATE TABLE payroll_retro_adjustments (
    id                   UUID        NOT NULL DEFAULT gen_random_uuid(),
    org_id               UUID        NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    run_id               UUID        NOT NULL,
    employee_id          UUID        NOT NULL,
    adjustment_kind      TEXT        NOT NULL DEFAULT 'RETRO'
                                     CHECK (adjustment_kind IN ('RETRO', 'PROVISIONAL_SETTLEMENT')),
    source_period        TEXT        NOT NULL CHECK (source_period ~ '^[0-9]{4}-(0[1-9]|1[0-2])$'),
    reason               TEXT        NOT NULL CHECK (char_length(btrim(reason)) BETWEEN 1 AND 500),
    delta_base_won       BIGINT      NOT NULL DEFAULT 0,
    delta_overtime_won   BIGINT      NOT NULL DEFAULT 0,
    delta_other_taxable_won BIGINT   NOT NULL DEFAULT 0,
    delta_nontaxable_won BIGINT      NOT NULL DEFAULT 0,
    withdraws_adjustment_id UUID     NULL,
    source_run_id        UUID        NULL,
    settled_codes        JSONB       NULL,
    created_by           UUID        NOT NULL,
    created_at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (id, org_id),
    -- NULL allows ordinary adjustments. Each original may be reversed only once.
    CONSTRAINT payroll_retro_adjustments_withdrawn_once UNIQUE (org_id, withdraws_adjustment_id),
    FOREIGN KEY (withdraws_adjustment_id, org_id) REFERENCES payroll_retro_adjustments(id, org_id),
    FOREIGN KEY (source_run_id, org_id) REFERENCES payroll_draft_runs(id, org_id),
    FOREIGN KEY (run_id, org_id) REFERENCES payroll_draft_runs(id, org_id) ON DELETE CASCADE,
    FOREIGN KEY (employee_id, org_id) REFERENCES employees(id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (created_by, org_id) REFERENCES users(id, org_id) ON DELETE RESTRICT,
    CHECK (delta_base_won <> 0 OR delta_overtime_won <> 0 OR delta_other_taxable_won <> 0 OR delta_nontaxable_won <> 0)
);

CREATE INDEX payroll_retro_adjustments_run_emp_idx
    ON payroll_retro_adjustments (org_id, run_id, employee_id, created_at DESC);

CREATE INDEX payroll_retro_adjustments_settled_source
    ON payroll_retro_adjustments (org_id, source_run_id, employee_id)
    WHERE (source_run_id IS NOT NULL);

ALTER TABLE payroll_retro_adjustments ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_retro_adjustments FORCE ROW LEVEL SECURITY;

CREATE POLICY org_isolation ON payroll_retro_adjustments
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);

REVOKE ALL ON TABLE payroll_retro_adjustments FROM PUBLIC, console_rt;
GRANT SELECT, INSERT ON payroll_retro_adjustments TO console_rt;

COMMENT ON TABLE payroll_retro_adjustments IS 'Append-only retroactive pay and provisional-rate settlement adjustments recorded on a payroll run';
COMMENT ON COLUMN payroll_retro_adjustments.id IS 'pd:none -- retroactive or settlement adjustment identifier';
COMMENT ON COLUMN payroll_retro_adjustments.org_id IS 'pd:none -- tenant organization boundary';
COMMENT ON COLUMN payroll_retro_adjustments.run_id IS 'pd:none -- target payroll draft run identifier';
COMMENT ON COLUMN payroll_retro_adjustments.employee_id IS 'pd:personal -- employee receiving the adjustment';
COMMENT ON COLUMN payroll_retro_adjustments.adjustment_kind IS 'pd:none -- RETRO for retroactive pay or PROVISIONAL_SETTLEMENT for confirmed-rate difference settlement';
COMMENT ON COLUMN payroll_retro_adjustments.source_period IS 'pd:none -- YYYY-MM attribution period being adjusted';
COMMENT ON COLUMN payroll_retro_adjustments.reason IS 'pd:personal -- operator reason for the adjustment';
COMMENT ON COLUMN payroll_retro_adjustments.delta_base_won IS 'pd:personal -- integer won base pay delta';
COMMENT ON COLUMN payroll_retro_adjustments.delta_overtime_won IS 'pd:personal -- integer won overtime pay delta';
COMMENT ON COLUMN payroll_retro_adjustments.delta_other_taxable_won IS 'pd:personal -- integer won taxable earnings delta other than base and overtime; the taxable total is base + overtime + this';
COMMENT ON COLUMN payroll_retro_adjustments.delta_nontaxable_won IS 'pd:personal -- integer won non-taxable earnings delta';
COMMENT ON COLUMN payroll_retro_adjustments.created_by IS 'pd:personal -- account that recorded the adjustment';
COMMENT ON COLUMN payroll_retro_adjustments.created_at IS 'pd:none -- UTC timestamp when the adjustment was recorded';

COMMENT ON COLUMN payroll_retro_adjustments.withdraws_adjustment_id IS
    'pd:none -- the adjustment on the same run this row reverses exactly, when it is a withdrawal';
COMMENT ON COLUMN payroll_retro_adjustments.source_run_id IS
    'pd:none -- payroll run whose provisional premium difference a settlement settles';
COMMENT ON COLUMN payroll_retro_adjustments.settled_codes IS
    'pd:personal -- integer won settled per insurance deduction code by a provisional settlement';

ALTER TABLE payroll_line_calculations ADD COLUMN retro_adjustment_won BIGINT NOT NULL DEFAULT 0;
ALTER TABLE payroll_line_calculations ADD COLUMN wage_source_kind TEXT NOT NULL DEFAULT 'IMPORT';
-- The insurance inputs this version used, so a later settlement recomputes from the same
-- figures. NULL basis: written by a release that did not record them.
ALTER TABLE payroll_line_calculations ADD COLUMN insurance_basis_won BIGINT NULL;
ALTER TABLE payroll_line_calculations ADD COLUMN pension_standard_monthly_income_won BIGINT NULL;

GRANT INSERT (retro_adjustment_won, wage_source_kind, insurance_basis_won, pension_standard_monthly_income_won)
    ON public.payroll_line_calculations TO console_rt;

COMMENT ON COLUMN payroll_line_calculations.retro_adjustment_won IS 'pd:personal -- net integer won retroactive adjustment folded into this calculation version';
COMMENT ON COLUMN payroll_line_calculations.wage_source_kind IS 'pd:none -- provenance of base wage figures used for calculation';
COMMENT ON COLUMN payroll_line_calculations.insurance_basis_won IS 'pd:personal -- integer won remuneration the social insurance premiums of this version were rated on';
COMMENT ON COLUMN payroll_line_calculations.pension_standard_monthly_income_won IS 'pd:personal -- declared national pension standard monthly income used by this version, when one was declared';
