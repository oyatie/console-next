// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a statement over the lines `l` of one run joins to them once, not anew for each line.

/// Joins it as `c` to the lines `l` of the run `$run`, after `JOIN` or `LEFT JOIN`: the rows of
/// `payroll_current_line_calculations`, with every column of the table. The database's statistics do not know a
/// run while it is worked on: it expects one line, and may then read all calculations, or the whole run, again
/// for each. `OFFSET 0` leaves it one way: for each line, the one row its version names.
#[macro_export]
macro_rules! calculation_in_force {
    ($run:literal) => {
        concat!(
            "LATERAL (SELECT * FROM payroll_line_calculations f WHERE f.org_id = l.org_id AND f.line_id = l.id \
             AND f.version = (SELECT max(v.version) FROM payroll_line_calculations v WHERE v.run_id = ",
            $run,
            ") OFFSET 0) c ON l.calculation_status IN ('READY_FOR_REVIEW', 'APPROVED', 'ISSUED')"
        )
    };
}

/// Whether a question of the run in one of `$statuses` is about the line: about it by name, or about its
/// person on no line. Both lists are read once, however many lines ask.
macro_rules! line_in_question {
    ($run:literal, $statuses:literal) => {
        concat!(
            "COALESCE(l.id IN (SELECT ex.line_id FROM payroll_run_exceptions ex WHERE ex.run_id = ",
            $run,
            " AND ex.line_id IS NOT NULL AND ex.status IN (",
            $statuses,
            ") AND ex.detail->'unlisted_days' IS DISTINCT FROM '[]'::jsonb \
             AND ex.detail->'pension_not_insured' IS DISTINCT FROM 'false'::jsonb \
             AND ex.detail->'overtime_open_minutes' IS DISTINCT FROM 'null'::jsonb) \
             OR l.employee_id IN (SELECT ex.employee_id FROM payroll_run_exceptions ex WHERE ex.run_id = ",
            $run,
            " AND ex.line_id IS NULL AND ex.status IN (",
            $statuses,
            ") AND ex.detail->'unlisted_days' IS DISTINCT FROM '[]'::jsonb \
             AND ex.detail->'overtime_open_minutes' IS DISTINCT FROM 'null'::jsonb), false)"
        )
    };
}
