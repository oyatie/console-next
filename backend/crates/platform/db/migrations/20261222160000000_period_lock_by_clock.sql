-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- An unlock window ends by the clock. now() is when the transaction began, so a write that began
-- in the window and waited past its end for the period lock key still found the period open. The
-- rest of the body is the current one.
CREATE OR REPLACE FUNCTION period_lock_effective(p period_locks)
RETURNS boolean LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT p.unlocked_at IS NULL
        OR (
            coalesce(p.relock_at <= clock_timestamp(), false)
            AND NOT EXISTS (
                SELECT 1 FROM period_locks s
                WHERE s.org_id = p.org_id
                  AND s.domain = p.domain
                  AND s.pay_group_id IS NOT DISTINCT FROM p.pay_group_id
                  AND s.period_start = p.period_start
                  AND s.period_end = p.period_end
                  AND s.locked_at > p.unlocked_at
            )
        )
$$;
