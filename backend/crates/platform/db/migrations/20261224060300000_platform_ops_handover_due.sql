-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- Whether a company runs out of holders of the ops account: every active one has a confirmed exit and no other job there.
-- A function of its own, so the facts read by the release before keep their shape.
SET LOCAL lock_timeout = '2s';

CREATE FUNCTION platform_ops_handover_due(p_id UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp SET row_security = off
AS $$
 SELECT COALESCE(bool_and(e.id IS NOT NULL AND e.employment_status = 'EXITED' AND NOT EXISTS (
   SELECT 1 FROM employee_person_bindings own
     JOIN employee_person_bindings other ON other.org_id = own.org_id
      AND other.person_id = own.person_id AND other.employee_id <> own.employee_id
     JOIN employees job ON job.org_id = other.org_id AND job.id = other.employee_id
    WHERE own.org_id = p_id AND own.employee_id = e.id AND job.merged_into_employee_id IS NULL
      AND job.employment_status <> 'VOIDED'
      AND (job.employment_status <> 'EXITED' OR job.exit_on > GREATEST(e.exit_on, (now() AT TIME ZONE 'Asia/Seoul')::date - 1)))), false)
 FROM users u LEFT JOIN employees e ON e.org_id = u.org_id AND e.id = u.employee_id
 WHERE u.org_id = p_id AND u.is_tenant_ops AND u.is_active
$$;
REVOKE ALL ON FUNCTION platform_ops_handover_due(UUID) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION platform_ops_handover_due(UUID) TO console_rt;
