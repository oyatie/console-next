// SPDX-License-Identifier: LicenseRef-Proprietary
//! A sheet of every roster column, and what it leaves on a person and in the staging table.

use console_hr_domain::import::detect::WorkbookMappingRequest;
use serde_json::Value;

use crate::harness::{Importer, decisions, table};

/// Each column under its field's own key (the Korean labels are proved by the domain's
/// label test); the qualifications run over two numbered columns.
const HEADER: [&str; 16] = [
    "employee_number",
    "name",
    "hire_date",
    "nationality",
    "residence_status",
    "first_hire_date",
    "leave_base_date",
    "leave_settlement_basis",
    "work_arrangement",
    "qualifications1",
    "qualifications2",
    "register_note",
    "severance_interim_date",
    "personal_email",
    "address",
    "register_note2",
];

pub(crate) async fn facts(i: &Importer, number: &str) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('nationality', f.nationality, 'residence_status', f.residence_status, \
         'first_hire_date', f.first_hire_date, 'leave_base_date', f.leave_base_date, \
         'leave_settlement_basis', f.leave_settlement_basis, 'work_arrangement', f.work_arrangement, \
         'qualifications', f.qualifications, 'severance_interim_date', f.severance_interim_date, \
         'register_note', r.register_note, 'personal_email', f.personal_email, \
         'address', (SELECT jsonb_strip_nulls(to_jsonb(a) - '{org_id,id,employee_id,created_by,created_at}'::text[]) \
                     FROM employee_addresses a WHERE a.org_id = r.org_id AND a.id = r.address_id)) \
         FROM employees e LEFT JOIN employee_personal_facts f ON f.org_id = e.org_id AND f.employee_id = e.id \
         LEFT JOIN employee_register_facts r ON r.org_id = e.org_id AND r.employee_id = e.id \
         WHERE e.org_id = $1 AND e.employee_number = $2",
    )
    .bind(i.org())
    .bind(number)
    .fetch_one(&i.owner)
    .await
    .unwrap()
}

/// Previews and plans a sheet of [`HEADER`] and `lines`, each row's cells joined by `|`.
pub(crate) async fn run(
    i: &Importer,
    lines: &[&str],
) -> (
    uuid::Uuid,
    console_hr_adapter_postgres::import::types::EmployeeImportDryRunSummary,
) {
    let cells: Vec<Vec<&str>> = lines.iter().map(|l| l.split('|').collect()).collect();
    let rows: Vec<&[&str]> = std::iter::once(&HEADER[..])
        .chain(cells.iter().map(Vec::as_slice))
        .collect();
    let run = i
        .preview(
            "roster.xlsx",
            &[table("Roster", 0, &rows)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    (run, plan)
}

pub(crate) async fn staged(i: &Importer) -> i64 {
    i.count("SELECT count(*) FROM data_import_row_facts WHERE org_id = $1")
        .await
}

pub(crate) fn by_number<'a>(
    plan: &'a console_hr_adapter_postgres::import::types::EmployeeImportDryRunSummary,
    number: &str,
) -> &'a console_hr_domain::import::plan::PlannedRow {
    plan.rows
        .iter()
        .find(|r| r.employee_number.as_deref() == Some(number))
        .unwrap()
}
