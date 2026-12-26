-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — register the audits of a kept record on the existing attendance hint.
--
-- Rollback rehearsal (an older release on this schema): its binary never writes attendance.record.keep or its undo, so
-- the rows map nothing for it. Rollback: DELETE FROM realtime_topic_map WHERE action LIKE 'attendance.record.keep%'.
SET LOCAL lock_timeout = '2s';

-- Keeping the record of a day, or taking that back, re-reads every open attendance screen, as a save does.
INSERT INTO realtime_topic_map (target_type, action, resource_type, carries_id) VALUES
    ('attendance_entry', 'attendance.record.keep', 'attendance_day', false),
    ('attendance_entry', 'attendance.record.keep_undo', 'attendance_day', false)
ON CONFLICT DO NOTHING;
