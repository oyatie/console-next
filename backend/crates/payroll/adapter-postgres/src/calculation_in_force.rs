// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a statement over the lines `l` of one run joins to them once, not anew for each line, and which of the
//! settled overtime counts.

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

/// Whether a settlement `o` still says what its run pays: it is of its person's last source there, and the person
/// has a line on the run. The run pays nothing for whoever moved or left before it was approved, and counts them
/// again once they are back. With `$run`, for every settlement of that run: its lines are read once. Without it,
/// for a few found by their person: the line is found by the person too, not among all lines of the run, which is
/// what `IS TRUE` is for.
macro_rules! settlement_counts {
    ($run:literal) => {
        settlement_counts!(@ "COALESCE(o.employee_id IN (SELECT l.employee_id FROM payroll_draft_lines l WHERE l.run_id=", $run,
            " AND l.calculation_status<>'VOID'), false)")
    };
    () => {
        settlement_counts!(@ "EXISTS (SELECT 1 FROM payroll_draft_lines l WHERE (l.org_id,l.employee_id)=(o.org_id,o.employee_id) \
             AND (l.run_id=o.run_id) IS TRUE AND l.calculation_status<>'VOID')")
    };
    (@ $($on_the_run:literal),+) => {
        concat!(
            "o.revision=(SELECT max(s.revision) FROM payroll_wage_sources s WHERE \
               (s.org_id,s.run_id,s.employee_id)=(o.org_id,o.run_id,o.employee_id)) AND ",
            $($on_the_run),+
        )
    };
}
