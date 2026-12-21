-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — map a bulk job's progress event to its realtime topic, so its screen follows each batch.
SET LOCAL lock_timeout = '2s';

INSERT INTO realtime_topic_map (target_type, action, resource_type, carries_id) VALUES
    ('employee_bulk_job', 'employee.bulk_job.progress', 'bulk_job', true)
ON CONFLICT DO NOTHING;

-- The submitter's own door: each change of a job also reaches the account that submitted it, keyed by that
-- account as a workspace change is, since a submitter whose grants cover part of the tenant holds no door to the
-- job's own topic.
CREATE FUNCTION employee_bulk_job_submitter_hint() RETURNS TRIGGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp
AS $$
BEGIN
    INSERT INTO resource_changes (org_id, audit_event_id, resource_type, resource_id)
    SELECT NEW.org_id, NEW.audit_event_id, 'bulk_job_own', j.requested_by::text
      FROM employee_bulk_jobs j
     WHERE j.org_id = NEW.org_id AND j.id = NEW.resource_id::uuid;
    RETURN NULL;
END;
$$;
REVOKE ALL ON FUNCTION employee_bulk_job_submitter_hint() FROM PUBLIC;
CREATE TRIGGER employee_bulk_job_submitter_hint AFTER INSERT ON resource_changes
FOR EACH ROW WHEN (NEW.resource_type = 'bulk_job') EXECUTE FUNCTION employee_bulk_job_submitter_hint();
