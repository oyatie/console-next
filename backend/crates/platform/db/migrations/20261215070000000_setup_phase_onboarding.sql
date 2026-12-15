-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — the settings onboarding test also holds for the whole setup phase, so a loosening takes effect at once until go-live.
SET LOCAL lock_timeout = '2s';

-- Setup is the whole time before go-live (owner): no decision runs under a setting until then, so the
-- loosening delay waits for go-live instead of the first employee. A paid payroll still ends it: money
-- has moved under the settings in force. The application's pre-check and the one live loosening trigger
-- function (tenant_setting_overrides_check) call this function. A missing phase row stays governed
-- (OPERATING), as everywhere else. SECURITY INVOKER as before: the runtime role reads only its own
-- tenant's row.
CREATE OR REPLACE FUNCTION tenant_setting_onboarding(p_org UUID)
RETURNS BOOLEAN
LANGUAGE sql STABLE
SET search_path = public, pg_temp
AS $$
    SELECT NOT EXISTS (
               SELECT 1 FROM payroll_draft_runs r
                WHERE r.org_id = p_org
                  AND r.status IN ('APPROVED', 'DISBURSEMENT_SCHEDULED', 'PAID', 'ISSUED'))
       AND (EXISTS (SELECT 1 FROM tenant_phase p WHERE p.org_id = p_org AND p.phase = 'SETUP')
            OR NOT EXISTS (SELECT 1 FROM employees e WHERE e.org_id = p_org))
$$;
