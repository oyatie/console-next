-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — creates a global table for the month each attendance recognition rule takes effect and records this release's month for the weekly 40-hour rule; an older binary reads nothing of it.
-- The owner decided that the weekly 40-hour rule applies from the month it ships, for every
-- tenant, and never reclassifies an earlier month, closed or not: a month paid before it
-- keeps its figures. The month is the one this migration runs in (Korean time), so it is the
-- release's own month on every database. Global, migration-only, SELECT-only to console_rt.
SET LOCAL lock_timeout = '2s';

CREATE TABLE attendance_recognition_rules (
    rule_version    TEXT PRIMARY KEY CHECK (rule_version ~ '^[A-Z][A-Z0-9_]{2,63}$'),
    effective_month DATE NOT NULL CHECK (date_trunc('month', effective_month)::date = effective_month)
);

COMMENT ON TABLE attendance_recognition_rules IS 'The month each attendance recognition rule takes effect; an earlier month keeps the rule before it';
COMMENT ON COLUMN attendance_recognition_rules.rule_version IS 'pd:none — the recognition rule';
COMMENT ON COLUMN attendance_recognition_rules.effective_month IS 'pd:none — first month the rule classifies';

REVOKE ALL PRIVILEGES ON attendance_recognition_rules FROM PUBLIC, console_rt;
GRANT SELECT ON attendance_recognition_rules TO console_rt;

INSERT INTO attendance_recognition_rules (rule_version, effective_month)
VALUES ('ATTENDANCE_RECOGNITION_V2', date_trunc('month', now() AT TIME ZONE 'Asia/Seoul')::date);
