-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — A trigger on payroll_draft_lines clears an exact hour or day column when a write changes only its two-decimal column; it changes nothing the previous release writes or reads.
SET LOCAL lock_timeout = '2s';

-- The previous release re-materialises a line by writing the two-decimal
-- columns only. The exact column it left would then win over the fresh value
-- for every reader, so a write that changes the old column and not the exact
-- one clears the exact one: readers fall back to what was written last.
CREATE FUNCTION payroll_draft_lines_exact_follows_old() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.work_days IS DISTINCT FROM OLD.work_days AND NEW.work_days_exact IS NOT DISTINCT FROM OLD.work_days_exact THEN
        NEW.work_days_exact := NULL;
    END IF;
    IF NEW.paid_holiday_days IS DISTINCT FROM OLD.paid_holiday_days AND NEW.paid_holiday_days_exact IS NOT DISTINCT FROM OLD.paid_holiday_days_exact THEN
        NEW.paid_holiday_days_exact := NULL;
    END IF;
    IF NEW.regular_hours IS DISTINCT FROM OLD.regular_hours AND NEW.regular_minutes IS NOT DISTINCT FROM OLD.regular_minutes THEN
        NEW.regular_minutes := NULL;
    END IF;
    IF NEW.overtime_hours IS DISTINCT FROM OLD.overtime_hours AND NEW.overtime_minutes IS NOT DISTINCT FROM OLD.overtime_minutes THEN
        NEW.overtime_minutes := NULL;
    END IF;
    IF NEW.night_hours IS DISTINCT FROM OLD.night_hours AND NEW.night_minutes IS NOT DISTINCT FROM OLD.night_minutes THEN
        NEW.night_minutes := NULL;
    END IF;
    IF NEW.holiday_hours IS DISTINCT FROM OLD.holiday_hours AND NEW.holiday_minutes IS NOT DISTINCT FROM OLD.holiday_minutes THEN
        NEW.holiday_minutes := NULL;
    END IF;
    IF NEW.leave_used IS DISTINCT FROM OLD.leave_used AND NEW.leave_used_exact IS NOT DISTINCT FROM OLD.leave_used_exact THEN
        NEW.leave_used_exact := NULL;
    END IF;
    IF NEW.leave_remaining IS DISTINCT FROM OLD.leave_remaining AND NEW.leave_remaining_exact IS NOT DISTINCT FROM OLD.leave_remaining_exact THEN
        NEW.leave_remaining_exact := NULL;
    END IF;
    RETURN NEW;
END $$;

CREATE TRIGGER payroll_draft_lines_exact_follows_old BEFORE UPDATE ON payroll_draft_lines
    FOR EACH ROW EXECUTE FUNCTION payroll_draft_lines_exact_follows_old();
