-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- The last day the person behind a record works here, over all their jobs; NULL while one goes on without a confirmed
-- end. An exit confirmed ahead is an event waiting for its day; one recorded without a date is long over.
CREATE FUNCTION person_last_day(p_org UUID, p_employee UUID) RETURNS DATE
LANGUAGE sql STABLE SET search_path = public, pg_temp
AS $$
 SELECT CASE WHEN bool_and(ends IS NOT NULL) THEN max(ends) END FROM (
   SELECT CASE WHEN job.employment_status = 'EXITED' THEN COALESCE(job.exit_on, DATE '0001-01-01') ELSE (
       SELECT max(l.effective_date)::date FROM employee_lifecycle_events l
        WHERE l.org_id = job.org_id AND l.employee_id = job.id AND l.event_type = 'TERMINATE' AND l.state = 'SCHEDULED') END AS ends
     FROM employees job
    WHERE job.org_id = p_org AND job.merged_into_employee_id IS NULL AND job.employment_status <> 'VOIDED'
      AND (job.id = p_employee OR job.id IN (
        SELECT other.employee_id FROM employee_person_bindings own
          JOIN employee_person_bindings other ON other.org_id = own.org_id AND other.person_id = own.person_id
         WHERE own.org_id = p_org AND own.employee_id = p_employee))) jobs
$$;
REVOKE ALL ON FUNCTION person_last_day(UUID, UUID) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION person_last_day(UUID, UUID) TO console_rt;

-- Whether a tenant runs out of holders of the ops account: the last day of every active one is confirmed.
-- A function of its own, so the facts read by the release before keep their shape.
CREATE FUNCTION platform_ops_handover_due(p_id UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp SET row_security = off
AS $$
 SELECT COALESCE(bool_and(person_last_day(u.org_id, u.employee_id) IS NOT NULL), false)
   FROM users u WHERE u.org_id = p_id AND u.is_tenant_ops AND u.is_active
$$;
REVOKE ALL ON FUNCTION platform_ops_handover_due(UUID) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION platform_ops_handover_due(UUID) TO console_rt;
