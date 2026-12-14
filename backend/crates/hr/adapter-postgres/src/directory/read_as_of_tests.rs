// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]

use super::*;
use crate::directory::read_filters::{EmployeeListFilters, EmployeeListQuery, counted_employees};
use crate::directory::read_from::push_filtered_from;
use console_kernel_core::BranchScope;
use http::StatusCode;
use time::macros::date;

#[test]
fn register_export_refuses_as_of_with_422_and_directory_export_date_bounds_period_exit() {
    let as_of = date!(2025 - 06 - 30);

    let mut register_as_of = QueryBuilder::<Postgres>::new("");
    let err =
        push_export_select(&mut register_as_of, ExportLayout::Register, Some(as_of)).unwrap_err();
    assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err.code, REGISTER_AS_OF_UNSUPPORTED);

    let mut directory_as_of = QueryBuilder::<Postgres>::new("");
    push_export_select(&mut directory_as_of, ExportLayout::Standard, Some(as_of)).unwrap();
    let dir_sql = directory_as_of.into_sql().as_str().to_owned();
    assert!(
        dir_sql.contains("to_char(ao.hire_on, 'YYYY-MM-DD') AS hire_date"),
        "directory as_of export must project period hire_on: {dir_sql}"
    );
    assert!(
        dir_sql.contains(
            "CASE WHEN ao.exit_on <= $1::date THEN to_char(ao.exit_on, 'YYYY-MM-DD') ELSE NULL END AS exit_date"
        ),
        "directory as_of export must date-bound period exit_on <= as_of: {dir_sql}"
    );

    let mut register_current = QueryBuilder::<Postgres>::new("");
    push_export_select(&mut register_current, ExportLayout::Register, None).unwrap();
    assert_eq!(
        register_current.into_sql().as_str(),
        ExportLayout::Register.select()
    );

    let mut directory_current = QueryBuilder::<Postgres>::new("");
    push_export_select(&mut directory_current, ExportLayout::Standard, None).unwrap();
    assert_eq!(
        directory_current.into_sql().as_str(),
        ExportLayout::Standard.select()
    );
}

#[test]
fn as_of_resolves_employment_heads_periods_for_status_assignment_and_placement() {
    let absent = serde_json::to_value(EmployeeListQuery::default()).unwrap();
    assert!(absent.get("as_of").is_none());

    let bad: EmployeeListQuery = serde_json::from_value(serde_json::json!({
        "as_of": "not-a-date"
    }))
    .unwrap();
    assert!(EmployeeListFilters::from_query(&bad, &BranchScope::All).is_err());

    let query: EmployeeListQuery = serde_json::from_value(serde_json::json!({
        "as_of": "2025-06-30",
        "status": "ACTIVE",
        "in_probation": true,
        "department_missing": false,
        "home_branch_review_required": false
    }))
    .unwrap();
    let filters = EmployeeListFilters::from_query(&query, &BranchScope::All).unwrap();
    assert_eq!(
        filters.as_of.map(|d| d.to_string()).as_deref(),
        Some("2025-06-30")
    );

    let count_sql = counted_employees("SELECT count(*)", &filters)
        .into_sql()
        .as_str()
        .to_owned();
    assert!(count_sql.contains("FROM employment_heads h"), "{count_sql}");
    assert!(count_sql.contains(") ep ON TRUE"), "{count_sql}");
    assert!(count_sql.contains(") ao ON TRUE"), "{count_sql}");
    assert!(count_sql.contains(") ea ON TRUE"), "{count_sql}");
    assert!(count_sql.contains(") cp ON TRUE"), "{count_sql}");
    assert!(count_sql.contains("ao.status = 'EXITED'"), "{count_sql}");
    assert!(count_sql.contains("ao.status <> 'EXITED'"), "{count_sql}");
    assert!(count_sql.contains("ao.employed"), "{count_sql}");
    assert!(!count_sql.contains("entity_today()"), "{count_sql}");
    assert!(
        !count_sql.contains("employment_resolved_assignments"),
        "{count_sql}"
    );

    let mut list = QueryBuilder::<Postgres>::new("");
    push_employee_row_select(&mut list, filters.as_of);
    push_filtered_from(&mut list, &filters);
    let list_sql = list.into_sql().as_str().to_owned();
    assert!(
        list_sql.contains("to_char(ao.hire_on, 'YYYY-MM-DD') AS hire_date"),
        "{list_sql}"
    );
    assert!(list_sql.contains("ao.org_unit"), "{list_sql}");
    assert!(
        list_sql.contains("ao.status AS employment_status"),
        "{list_sql}"
    );
}
