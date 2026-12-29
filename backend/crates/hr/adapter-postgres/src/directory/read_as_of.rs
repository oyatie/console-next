// SPDX-License-Identifier: LicenseRef-Proprietary
//! As-of date SQL projections and joins for `GET /employees`, facets, and exports.
//!
//! When `as_of` is `None`, queries keep the fast `entity_today()` views unchanged.
//! When `as_of` is `Some(date)`, employment periods are resolved from `employment_heads`
//! (falling back to `employees` when no period row exists), so rehires and transfers
//! evaluate their historical status, dates, and placement accurately as of `date`.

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
        Some(_) => {
            builder.push(
                "(e.merged_into_employee_id IS NULL AND ao.employed \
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

/// Joins `ep` (the `employment_heads` period applicable on `date`, falling back to `e`
/// when no period row exists) and `ao` (status, dates, org unit, and position on `date`).
pub(crate) fn push_as_of_lifecycle_join(builder: &mut QueryBuilder<Postgres>, date: Date) {
    builder.push(concat!(
        " LEFT JOIN LATERAL (SELECT COALESCE(",
        crate::employment_start!(),
        ", e.hire_on) AS hire_on, \
         CASE WHEN h.id IS NOT NULL THEN h.exit_date ELSE e.exit_on END AS exit_on, \
         CASE WHEN h.id IS NOT NULL AND EXISTS ( \
             SELECT 1 FROM employment_heads later \
             WHERE later.org_id = e.org_id AND later.employee_id = e.id \
               AND later.hire_date IS NOT NULL AND later.hire_date > h.hire_date \
         ) THEN 'ACTIVE' ELSE e.employment_status END AS period_status \
         FROM (SELECT 1) _as_of_period \
         LEFT JOIN LATERAL ( \
             SELECT h.id, h.org_id, h.employee_id, h.hire_date, h.exit_date, h.cause \
             FROM employment_heads h \
             WHERE h.org_id = e.org_id AND h.employee_id = e.id AND h.hire_date IS NOT NULL \
             ORDER BY (h.hire_date <= "
    ));
    builder.push_bind(date);
    builder.push("::date AND (h.exit_date IS NULL OR h.exit_date >= ");
    builder.push_bind(date);
    builder.push("::date)) DESC, (h.hire_date <= ");
    builder.push_bind(date);
    builder.push("::date) DESC, CASE WHEN h.hire_date <= ");
    builder.push_bind(date);
    builder
        .push("::date THEN h.hire_date END DESC, h.hire_date ASC LIMIT 1) h ON TRUE) ep ON TRUE ");

    builder.push(" LEFT JOIN LATERAL (SELECT ep.hire_on, ep.exit_on, (e.employment_status <> 'VOIDED' AND entity_employed_on(");
    builder.push_bind(date);
    builder.push("::date, ep.hire_on, ep.exit_on, ep.period_status)) AS employed, ");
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
        " AS position, CASE WHEN e.employment_status = 'VOIDED' THEN 'VOIDED' WHEN ep.hire_on > ",
    );
    builder.push_bind(date);
    builder.push("::date THEN 'PRE_HIRE' WHEN entity_employed_on(");
    builder.push_bind(date);
    builder.push("::date, ep.hire_on, ep.exit_on, ep.period_status) THEN ");
    builder.push(format!(
        "COALESCE((SELECT l.to_status FROM employee_lifecycle_events l \
         WHERE {LIVE_EVENT} AND l.to_status IN ('ACTIVE', 'ON_LEAVE') \
           AND (ep.hire_on IS NULL OR entity_try_iso_date(l.effective_date) >= ep.hire_on) \
           AND (ep.exit_on IS NULL OR entity_try_iso_date(l.effective_date) <= ep.exit_on) \
           AND entity_try_iso_date(l.effective_date) <= "
    ));
    builder.push_bind(date);
    builder.push(format!(
        "::date AND {NOT_VOIDED} ORDER BY l.effective_date DESC, l.created_at DESC, l.id DESC LIMIT 1), \
         (SELECT l.from_status FROM employee_lifecycle_events l \
          WHERE {LIVE_EVENT} AND l.from_status IN ('ACTIVE', 'ON_LEAVE') \
            AND (ep.hire_on IS NULL OR entity_try_iso_date(l.effective_date) >= ep.hire_on) \
            AND (ep.exit_on IS NULL OR entity_try_iso_date(l.effective_date) <= ep.exit_on) \
            AND entity_try_iso_date(l.effective_date) > "
    ));
    builder.push_bind(date);
    builder.push(format!(
        "::date AND {NOT_VOIDED} ORDER BY l.effective_date ASC, l.created_at ASC, l.id ASC LIMIT 1), \
         entity_employment_status_on("
    ));
    builder.push_bind(date);
    builder.push(
        "::date, ep.hire_on, ep.exit_on, ep.period_status)) ELSE entity_employment_status_on(",
    );
    builder.push_bind(date);
    builder.push("::date, ep.hire_on, ep.exit_on, ep.period_status) END AS status) ao ON TRUE ");
    push_as_of_worksite_join(builder, date);
}

/// Joins `aw`: the recorded place of work and its address on `date`, both from one row: the last
/// transfer by then that named one, else what the first one after it replaced, else today's.
fn push_as_of_worksite_join(builder: &mut QueryBuilder<Postgres>, date: Date) {
    let named = format!(
        "FROM employee_lifecycle_events l WHERE {LIVE_EVENT} AND l.to_worksite_name IS NOT NULL \
         AND {NOT_VOIDED} AND entity_try_iso_date(l.effective_date)"
    );
    builder.push(format!(
        " LEFT JOIN LATERAL (SELECT w.name, w.address FROM ( \
         (SELECT 1 AS pick, l.to_worksite_name AS name, l.to_worksite_address AS address {named} <= "
    ));
    builder.push_bind(date);
    builder.push(format!(
        "::date ORDER BY l.effective_date DESC, l.created_at DESC, l.id DESC LIMIT 1) \
         UNION ALL (SELECT 2, l.from_worksite_name, l.from_worksite_address {named} > "
    ));
    builder.push_bind(date);
    builder.push(
        "::date ORDER BY l.effective_date, l.created_at, l.id LIMIT 1) \
         UNION ALL SELECT 3, e.worksite_name, e.worksite_address) w \
         ORDER BY w.pick LIMIT 1) aw ON TRUE ",
    );
}

/// Joins `ea`: legal entity and workplace assignment resolved as of `date` (requires `ao`).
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
    builder.push("::date)) OR (ao.status = 'EXITED' AND a.valid_from <= ");
    builder.push_bind(date);
    builder.push("::date) OR (ao.status = 'PRE_HIRE' AND a.valid_from > ");
    builder.push_bind(date);
    builder.push("::date)) ORDER BY a.valid_from <= ");
    builder.push_bind(date);
    builder.push("::date DESC, CASE WHEN a.valid_from <= ");
    builder.push_bind(date);
    builder.push("::date THEN a.valid_from END DESC, a.valid_from LIMIT 1) ea ON TRUE ");
}

/// Joins `cp`: active placement as of `date` (requires `ao` and `ea` to be joined first).
pub(crate) fn push_as_of_placement_join(builder: &mut QueryBuilder<Postgres>, _date: Date) {
    builder.push(
        " LEFT JOIN LATERAL (SELECT ea.employee_id WHERE ea.workplace_id IS NOT NULL \
         AND ao.status <> 'EXITED') cp ON TRUE ",
    );
}

/// Pushes the `SELECT ...` projection for [`crate::directory::read_list`].
pub(crate) fn push_employee_row_select(builder: &mut QueryBuilder<Postgres>, as_of: Option<Date>) {
    let Some(date) = as_of else {
        builder.push(crate::directory::read_list::EMPLOYEE_ROW_SELECT);
        return;
    };
    builder.push(
        "SELECT e.id, e.company, e.name, console_employee_person(e.org_id,e.id) AS person_id, \
         e.employee_number, ao.org_unit, ao.org_unit_id, e.job, ao.position, \
         aw.name AS worksite_name, aw.address AS worksite_address, to_char(ao.hire_on, 'YYYY-MM-DD') AS hire_date, \
         CASE WHEN ao.exit_on <= ",
    );
    builder.push_bind(date);
    builder.push(concat!(
        "::date THEN to_char(ao.exit_on, 'YYYY-MM-DD') ELSE NULL END AS exit_date, \
         ao.status AS employment_status, \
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
        " AS register_review_required, cp.employee_id IS NULL AS home_branch_review_required, \
         NULL::TEXT AS grade_label, NULLIF(btrim(ao.position), '') AS job_title_label, NULL::TEXT AS position_kind_label"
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

/// The standard export as of a day, bound at each `$day`.
const STANDARD_AS_OF: &str = concat!(
    "SELECT CASE WHEN ao.exit_on <= $day THEN to_char(ao.exit_on, 'YYYY-MM-DD') ELSE NULL END AS exit_date, ",
    crate::export_name_sql!(company, "$day"),
    " AS company, e.name, e.employee_number, ao.org_unit, p.employment_type, \
     e.job, ao.position, to_char(ao.hire_on, 'YYYY-MM-DD') AS hire_date, \
     ao.status AS employment_status, e.leave_remaining::TEXT AS leave_remaining, ",
    crate::export_name_sql!(workplace, "$day"),
    " AS workplace"
);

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
            for (index, part) in STANDARD_AS_OF.split("$day").enumerate() {
                if index > 0 {
                    builder.push_bind(date).push("::date");
                }
                builder.push(part);
            }
            Ok(())
        }
        ExportLayout::Register => unreachable!("validated above"),
    }
}

#[cfg(test)]
#[path = "read_as_of_tests.rs"]
mod tests;
