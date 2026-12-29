-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — only takes the new functions from everybody; no object of the running release changes.
-- contract-of: 20261025010000003
SET LOCAL lock_timeout = '2s';

-- Whose audit rows wait for more than two days to be emptied, and for how many days that is still to go on.
-- The daily job writes it down: finding out means reading all old rows, too much for a page.
CREATE TABLE audit_rows_late (
    company_id UUID PRIMARY KEY,
    late_days INTEGER NOT NULL CHECK (late_days > 2),
    days_left INTEGER NOT NULL CHECK (days_left > 0)
);
COMMENT ON COLUMN audit_rows_late.company_id IS 'pd:none — customer whose rows wait';
COMMENT ON COLUMN audit_rows_late.late_days IS 'pd:none — how long the oldest has been waiting';
COMMENT ON COLUMN audit_rows_late.days_left IS 'pd:none — how long the job still needs at its daily limit';
REVOKE ALL ON audit_rows_late FROM PUBLIC, console_rt;

-- The days the oldest row of a company has been waiting, written down when there are more than two.
-- shortcut: the weight of all rows is taken from a thousand of them; weigh each once days_left misleads somebody.
CREATE FUNCTION audit_note_late(p_company UUID, p_rows_a_day INTEGER) RETURNS INTEGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    late INTEGER := audit_rows_overdue_days(p_company);
BEGIN
    DELETE FROM audit_rows_late l
     WHERE l.company_id = p_company OR NOT EXISTS (SELECT 1 FROM organizations o WHERE o.id = l.company_id);
    IF p_company IS NOT NULL AND late > 2 THEN
        WITH waiting AS MATERIALIZED (
            SELECT a.id FROM audit_events a JOIN (SELECT rule, now() - make_interval(years => company_retention_years(p_company, rule)) AS until
                FROM unnest(ARRAY['audit.access_log.retention', 'audit.permission_change.retention']) rule) r
                ON r.rule = audit_row_rule(a.action, a.after_snap) AND a.created_at < r.until
             WHERE a.org_id = p_company AND a.emptied_at IS NULL),
        weighed AS (
            SELECT avg(CASE WHEN e.after_snap IS DISTINCT FROM a.after_snap THEN 10 ELSE 1 END) AS weight
              FROM (SELECT id FROM waiting LIMIT 1000) w JOIN audit_events a USING (id) CROSS JOIN LATERAL audit_row_emptied(a, now()) e)
        INSERT INTO audit_rows_late
        SELECT p_company, late, ceil((SELECT count(*) FROM waiting) * weight / p_rows_a_day) FROM weighed;
    END IF;
    RETURN late;
END $$;

CREATE FUNCTION platform_audit_rows_late(p_id UUID) RETURNS TABLE(audit_rows_late_days INTEGER, audit_rows_days_left INTEGER)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp ROWS 1 AS $$
    SELECT late_days, days_left FROM audit_rows_late WHERE company_id = p_id
$$;

-- When the last of a removed company's audit rows loses its names.
CREATE FUNCTION audit_rows_kept_until(p_company UUID, p_erased_at TIMESTAMPTZ) RETURNS TIMESTAMPTZ
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT p_erased_at + make_interval(years => GREATEST(access_log_years, permission_change_years))
      FROM removed_companies WHERE company_id = p_company
$$;

REVOKE ALL ON FUNCTION audit_note_late(UUID, INTEGER), platform_audit_rows_late(UUID), audit_rows_kept_until(UUID, TIMESTAMPTZ) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION audit_note_late(UUID, INTEGER), platform_audit_rows_late(UUID), audit_rows_kept_until(UUID, TIMESTAMPTZ) TO console_rt;
