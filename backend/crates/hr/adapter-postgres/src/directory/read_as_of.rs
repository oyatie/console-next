// SPDX-License-Identifier: LicenseRef-Proprietary
//! As-of date SQL projections and joins for `GET /employees`, facets, and exports.
//!
//! When `as_of` is `None`, queries keep the fast `entity_today()` views unchanged.
//! When `as_of` is `Some(date)`, employment status, legal entity/workplace placement,
//! department, position, probation, and review predicates evaluate as of `date`.

use sqlx::{Postgres, QueryBuilder};
use time::Date;

use crate::HrError;
use crate::directory::read_export_register::ExportLayout;
use console_kernel_core::KernelError;

const LIVE_EVENT: &str = "l.org_id = e.org_id AND l.employee_id = e.id \
    AND l.state IN ('APPLIED', 'SCHEDULED') AND l.event_type <> 'RESCIND'";
const NOT_VOIDED: &str = "NOT EXISTS (SELECT 1 FROM employee_lifecycle_events v \
    WHERE v.org_id = l.org_id AND v.employee_id = l.employee_id \
      AND v.voids_event_id = l.id AND v.state NOT IN ('CANCELLED', 'APPLY_FAILED'))";

fn push_event_field(
    builder: &mut QueryBuilder<Postgres>,
    date: Date,
    to_col: &str,
    from_col: &str,
    fallback: &str,
    filter: Option<&str>,
) {
    let extra = filter.unwrap_or("");
    builder.push(format!(
        "COALESCE((SELECT l.{to_col} FROM employee_lifecycle_events l \
         WHERE {LIVE_EVENT} AND l.{to_col} IS NOT NULL {extra} \
           AND entity_try_iso_date(l.effective_date) <= "
    ));
    builder.push_bind(date);
    builder.push(format!(
        "::date AND {NOT_VOIDED} ORDER BY l.effective_date DESC, l.created_at DESC, l.id DESC LIMIT 1), \
         (SELECT l.{from_col} FROM employee_lifecycle_events l \
          WHERE {LIVE_EVENT} AND l.{from_col} IS NOT NULL {extra} \
            AND entity_try_iso_date(l.effective_date) > "
    ));
    builder.push_bind(date);
    builder.push(format!(
        "::date AND {NOT_VOIDED} ORDER BY l.effective_date ASC, l.created_at ASC, l.id ASC LIMIT 1), \
         {fallback})"
    ));
}

/// Pushes the effective employment status expression (uses `ao.status` when `as_of` is set).
pub(crate) fn push_status_expr(builder: &mut QueryBuilder<Postgres>, as_of: Option<Date>) {
    if as_of.is_some() {
        builder.push("ao.status");
    } else {
        builder.push(
            "entity_employment_status_on(entity_today(), e.hire_on, e.exit_on, e.employment_status)",
        );
    }
}

/// Pushes the `DEPARTMENT_MISSING` boolean expression evaluated on `as_of` (or today).
pub(crate) fn push_department_missing(builder: &mut QueryBuilder<Postgres>, as_of: Option<Date>) {
    match as_of {
        None => {
            builder.push(crate::directory::read_filters::DEPARTMENT_MISSING);
        }
        Some(date) => {
            builder.push("(e.merged_into_employee_id IS NULL AND entity_employed_on(");
            builder.push_bind(date);
            builder.push(
                "::date, e.hire_on, e.exit_on, e.employment_status) \
                 AND (ao.org_unit_id IS NULL OR ao.org_unit_id NOT IN (SELECT department_unit_ids())) \
                 AND e.id NOT IN (SELECT supervised_without_department_employee_ids()))",
            );
        }
    }
}

/// Pushes the `IN_PROBATION` boolean expression evaluated on `as_of` (or today).
pub(crate) fn push_in_probation(builder: &mut QueryBuilder<Postgres>, as_of: Option<Date>) {
    match as_of {
        None => {
            builder.push(crate::directory::read_filter_groups::IN_PROBATION);
        }
        Some(date) => {
            builder.push(
                "(p.probation_end_date IS NOT NULL AND p.probation_confirmed_at IS NULL \
                 AND p.probation_end_date >= ",
            );
            builder.push_bind(date);
            builder.push("::date)");
        }
    }
}

/// Joins `ao`: historical/future org unit, position, and status as of `date`.
pub(crate) fn push_as_of_lifecycle_join(builder: &mut QueryBuilder<Postgres>, date: Date) {
    builder.push(" LEFT JOIN LATERAL (SELECT ");
    push_event_field(
        builder,
        date,
        "to_org_unit_id",
        "from_org_unit_id",
        "e.org_unit_id",
        None,
    );
    builder.push(" AS org_unit_id, ");
    push_event_field(
        builder,
        date,
        "to_org_unit",
        "from_org_unit",
        "e.org_unit",
        None,
    );
    builder.push(" AS org_unit, ");
    push_event_field(
        builder,
        date,
        "to_position",
        "from_position",
        "e.position",
        None,
    );
    builder.push(
        " AS position, CASE WHEN e.employment_status = 'VOIDED' THEN 'VOIDED' WHEN e.hire_on > ",
    );
    builder.push_bind(date);
    builder.push("::date THEN 'PRE_HIRE' WHEN entity_employed_on(");
    builder.push_bind(date);
    builder.push("::date, e.hire_on, e.exit_on, e.employment_status) THEN ");
    builder.push(format!(
        "COALESCE((SELECT l.to_status FROM employee_lifecycle_events l \
         WHERE {LIVE_EVENT} AND l.to_status IN ('ACTIVE', 'ON_LEAVE') \
           AND entity_try_iso_date(l.effective_date) <= "
    ));
    builder.push_bind(date);
    builder.push(format!(
        "::date AND {NOT_VOIDED} ORDER BY l.effective_date DESC, l.created_at DESC, l.id DESC LIMIT 1), \
         (SELECT l.from_status FROM employee_lifecycle_events l \
          WHERE {LIVE_EVENT} AND l.from_status IN ('ACTIVE', 'ON_LEAVE') \
            AND entity_try_iso_date(l.effective_date) > "
    ));
    builder.push_bind(date);
    builder.push(format!(
        "::date AND {NOT_VOIDED} ORDER BY l.effective_date ASC, l.created_at ASC, l.id ASC LIMIT 1), \
         entity_employment_status_on("
    ));
    builder.push_bind(date);
    builder.push(
        "::date, e.hire_on, e.exit_on, e.employment_status)) ELSE entity_employment_status_on(",
    );
    builder.push_bind(date);
    builder.push("::date, e.hire_on, e.exit_on, e.employment_status) END AS status) ao ON TRUE ");
}

/// Joins `ea`: legal entity and workplace assignment resolved as of `date`.
pub(crate) fn push_as_of_assignment_join(builder: &mut QueryBuilder<Postgres>, date: Date) {
    builder.push(
        " LEFT JOIN LATERAL (SELECT a.org_id, a.id, a.employee_id, a.legal_entity_id, \
         a.workplace_id, a.actor_id, a.command_id, a.valid_from, a.valid_to \
         FROM employment_assignments a WHERE a.org_id = e.org_id AND a.employee_id = e.id \
         AND a.superseded_at IS NULL AND ((a.valid_from <= ",
    );
    builder.push_bind(date);
    builder.push("::date AND (a.valid_to IS NULL OR a.valid_to > ");
    builder.push_bind(date);
    builder.push("::date)) OR (entity_employment_status_on(");
    builder.push_bind(date);
    builder
        .push("::date, e.hire_on, e.exit_on, e.employment_status) = 'EXITED' AND a.valid_from <= ");
    builder.push_bind(date);
    builder.push("::date) OR (entity_employment_status_on(");
    builder.push_bind(date);
    builder.push(
        "::date, e.hire_on, e.exit_on, e.employment_status) = 'PRE_HIRE' AND a.valid_from > ",
    );
    builder.push_bind(date);
    builder.push("::date)) ORDER BY a.valid_from <= ");
    builder.push_bind(date);
    builder.push("::date DESC, CASE WHEN a.valid_from <= ");
    builder.push_bind(date);
    builder.push("::date THEN a.valid_from END DESC, a.valid_from LIMIT 1) ea ON TRUE ");
}

/// Joins `cp`: active placement as of `date` (requires `ea` to be joined first).
pub(crate) fn push_as_of_placement_join(builder: &mut QueryBuilder<Postgres>, date: Date) {
    builder.push(
        " LEFT JOIN LATERAL (SELECT ea.employee_id WHERE ea.workplace_id IS NOT NULL \
         AND entity_employment_status_on(",
    );
    builder.push_bind(date);
    builder.push("::date, e.hire_on, e.exit_on, e.employment_status) <> 'EXITED') cp ON TRUE ");
}

/// Pushes the `SELECT ...` projection for [`crate::directory::read_list`].
pub(crate) fn push_employee_row_select(builder: &mut QueryBuilder<Postgres>, as_of: Option<Date>) {
    if as_of.is_none() {
        builder.push(crate::directory::read_list::EMPLOYEE_ROW_SELECT);
        return;
    }
    builder.push(concat!(
        "SELECT e.id, e.company, e.name, console_employee_person(e.org_id,e.id) AS person_id, \
         e.employee_number, ao.org_unit, ao.org_unit_id, e.job, ao.position, e.worksite_name, \
         e.worksite_address, to_char(e.hire_on, 'YYYY-MM-DD') AS hire_date, \
         to_char(e.exit_on, 'YYYY-MM-DD') AS exit_date, ao.status AS employment_status, \
         e.leave_accrued::TEXT AS leave_accrued, e.leave_used::TEXT AS leave_used, \
         e.leave_remaining::TEXT AS leave_remaining, b.id AS home_branch_id, \
         b.name AS home_branch_name, e.identity_resolution_strategy, \
         e.identity_resolution_confidence, ",
        crate::identity_review_sql!(),
        " AS identity_review_required, e.identity_name_only_merge, e.work_email, e.created_at, \
         e.updated_at, ea.legal_entity_id, ea.workplace_id, \
         p.contract_end_date::TEXT AS contract_end_date, p.employment_type, \
         lr.expected_return_date, ss.status_since, ne.id AS next_event_id, \
         ne.event_type AS next_event_type, ne.effective_date AS next_event_date, \
         fe.id AS failed_event_id, fe.event_type AS failed_event_type, \
         fe.effective_date AS failed_event_date, fe.failure_code AS failed_event_code, ",
        crate::register_review_sql!(),
        " AS register_review_required, cp.employee_id IS NULL AS home_branch_review_required"
    ));
}

/// Stable validation error code when `as_of` is requested on the statutory register layout.
pub(crate) const REGISTER_AS_OF_UNSUPPORTED: &str = "hr.export.register_as_of_unsupported";

/// Refuses `as_of` on the statutory worker register layout (422) while allowing directory
/// exports and non-as-of exports.
pub(crate) fn validate_export_as_of(
    layout: ExportLayout,
    as_of: Option<Date>,
) -> Result<(), HrError> {
    if layout == ExportLayout::Register && as_of.is_some() {
        return Err(HrError::from_kernel(
            KernelError::validation(
                "as_of is not supported for the statutory register export layout",
            )
            .with_code(REGISTER_AS_OF_UNSUPPORTED)
            .with_field("as_of"),
        ));
    }
    Ok(())
}

/// Pushes the `SELECT ...` projection for CSV exports (standard or register) on `as_of`.
pub(crate) fn push_export_select(
    builder: &mut QueryBuilder<Postgres>,
    layout: ExportLayout,
    as_of: Option<Date>,
) -> Result<(), HrError> {
    validate_export_as_of(layout, as_of)?;
    let Some(date) = as_of else {
        builder.push(layout.select());
        return Ok(());
    };
    match layout {
        ExportLayout::Standard => {
            builder.push(
                "SELECT e.company, e.name, e.employee_number, ao.org_unit, e.worksite_name, \
                 e.job, ao.position, to_char(e.hire_on, 'YYYY-MM-DD') AS hire_date, \
                 CASE WHEN e.exit_on <= ",
            );
            builder.push_bind(date);
            builder.push(
                "::date THEN to_char(e.exit_on, 'YYYY-MM-DD') ELSE NULL END AS exit_date, \
                 ao.status AS employment_status, \
                 e.leave_remaining::TEXT AS leave_remaining",
            );
            Ok(())
        }
        ExportLayout::Register => unreachable!("validated above"),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::directory::read_filters::{
        EmployeeListFilters, EmployeeListQuery, counted_employees,
    };
    use crate::directory::read_from::push_filtered_from;
    use console_kernel_core::BranchScope;
    use http::StatusCode;
    use time::macros::date;

    #[test]
    fn register_export_refuses_as_of_with_422_and_directory_export_date_bounds_exit_on() {
        let as_of = date!(2025 - 06 - 30);

        let mut register_as_of = QueryBuilder::<Postgres>::new("");
        let err = push_export_select(&mut register_as_of, ExportLayout::Register, Some(as_of))
            .unwrap_err();
        assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err.code, REGISTER_AS_OF_UNSUPPORTED);

        let mut directory_as_of = QueryBuilder::<Postgres>::new("");
        push_export_select(&mut directory_as_of, ExportLayout::Standard, Some(as_of)).unwrap();
        let dir_sql = directory_as_of.into_sql().as_str().to_owned();
        assert!(
            dir_sql.contains(
                "CASE WHEN e.exit_on <= $1::date THEN to_char(e.exit_on, 'YYYY-MM-DD') ELSE NULL END AS exit_date"
            ),
            "directory as_of export must date-bound exit_on <= as_of: {dir_sql}"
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
    fn as_of_roundtrips_and_evaluates_historical_joins() {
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
        assert!(count_sql.contains(") ao ON TRUE"), "{count_sql}");
        assert!(count_sql.contains(") ea ON TRUE"), "{count_sql}");
        assert!(count_sql.contains(") cp ON TRUE"), "{count_sql}");
        assert!(count_sql.contains("ao.status = ANY("), "{count_sql}");
        assert!(
            !count_sql.contains("employment_resolved_assignments"),
            "{count_sql}"
        );
        assert!(!count_sql.contains("entity_today()"), "{count_sql}");

        let mut list = QueryBuilder::<Postgres>::new("");
        push_employee_row_select(&mut list, filters.as_of);
        push_filtered_from(&mut list, &filters);
        let list_sql = list.into_sql().as_str().to_owned();
        assert!(list_sql.contains("ao.org_unit"), "{list_sql}");
        assert!(
            list_sql.contains("ao.status AS employment_status"),
            "{list_sql}"
        );
    }
}
