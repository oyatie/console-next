-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — A trigger on payroll_draft_lines drops the closed-attendance provenance when a write restates the time columns from imports alone; it changes nothing the previous release writes or reads.
SET LOCAL lock_timeout = '2s';

-- The previous release re-materialises a line from imported cells and knows nothing of
-- closed attendance. A write that changes the line's time but keeps the same close
-- snapshots is such a write (this release changes the snapshots whenever closed time
-- changes), so the line stops claiming closed attendance and its closed-only figure goes.
CREATE FUNCTION payroll_draft_lines_time_source_follows_old() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.time_source = 'CLOSED_ATTENDANCE'
       AND NEW.time_source IS NOT DISTINCT FROM OLD.time_source
       AND NEW.attendance_snapshot_ids IS NOT DISTINCT FROM OLD.attendance_snapshot_ids
       AND (NEW.work_days IS DISTINCT FROM OLD.work_days
            OR NEW.regular_hours IS DISTINCT FROM OLD.regular_hours
            OR NEW.overtime_hours IS DISTINCT FROM OLD.overtime_hours
            OR NEW.night_hours IS DISTINCT FROM OLD.night_hours
            OR NEW.holiday_hours IS DISTINCT FROM OLD.holiday_hours) THEN
        NEW.time_source := NULL;
        NEW.holiday_overtime_minutes := NULL;
        NEW.attendance_snapshot_ids := NULL;
    END IF;
    RETURN NEW;
END $$;

CREATE TRIGGER payroll_draft_lines_time_source_follows_old BEFORE UPDATE ON payroll_draft_lines
    FOR EACH ROW EXECUTE FUNCTION payroll_draft_lines_time_source_follows_old();
