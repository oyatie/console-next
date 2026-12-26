// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a person is paid by on a day.

/// `wage_unit_on!(org, employee, day)`: MONTHLY, ANNUAL, HOURLY or DAILY by payroll's own wage
/// record in force on the day, else the contract, else the employment profile. NULL where nothing
/// says. The three arguments are SQL expressions as string literals.
#[macro_export]
macro_rules! wage_unit_on {
    ($org:literal, $employee:literal, $day:literal) => {
        concat!(
            "COALESCE((SELECT w.wage_kind FROM employee_contract_wages w \
                 WHERE w.org_id = ", $org, " AND w.employee_id = ", $employee, " AND w.effective_from <= ", $day, " \
                 ORDER BY w.effective_from DESC LIMIT 1), \
               (SELECT k.pay_unit FROM employee_contracts k \
                 WHERE k.org_id = ", $org, " AND k.employee_id = ", $employee, " \
                   AND ", $day, " BETWEEN k.start_date AND COALESCE(k.end_date, 'infinity') \
                   AND NOT EXISTS (SELECT 1 FROM employee_contracts n WHERE n.org_id = k.org_id AND n.supersedes_id = k.id) \
                 ORDER BY k.start_date DESC, k.created_at DESC LIMIT 1), \
               (SELECT f.pay_unit FROM employee_employment_profiles f \
                 WHERE f.org_id = ", $org, " AND f.employee_id = ", $employee, "))"
        )
    };
}
