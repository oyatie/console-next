//! `GET /employees`: the page read and the row mapping shared with the detail
//! read (moved from `app/src/hr.rs`, R2-people).

use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::authz::{Tier, hr_reach_in};
use crate::directory::access_log::{DirectoryAccess, access_event, actor_employee_id};
use crate::directory::read_as_of;
use crate::directory::read_from::{cursor_employees, push_filtered_from, push_page_details};
use crate::directory::read_sort::{RosterCursor, RosterPaging};
use crate::directory::types::{
    EmployeeFailedEvent, EmployeeListItem, EmployeeNextEvent, EmployeePage, EmployeeResponse,
};
use crate::metrics::record_hr_read;
use crate::paging::{DEFAULT_LIMIT, MAX_LIMIT};
use crate::{HrError, HrService};

pub use crate::directory::read_filters::{
    EmployeeListFilters, EmployeeListQuery, MAX_EMPLOYEE_NUMBERS, counted_employees,
    filtered_employees,
};

pub fn employee_from_row(row: sqlx::postgres::PgRow) -> Result<EmployeeResponse, HrError> {
    Ok(EmployeeResponse {
        id: row.try_get("id")?,
        person_id: row.try_get("person_id")?,
        company: row.try_get("company")?,
        name: row.try_get("name")?,
        employee_number: row.try_get("employee_number")?,
        org_unit: row.try_get("org_unit")?,
        org_unit_id: row.try_get("org_unit_id")?,
        legal_entity_id: row.try_get("legal_entity_id")?,
        workplace_id: row.try_get("workplace_id")?,
        worksite_name: row.try_get("worksite_name")?,
        worksite: row.try_get("worksite_address")?,
        job: row.try_get("job")?,
        position: row.try_get("position")?,
        grade_label: row.try_get("grade_label")?,
        job_title_label: row.try_get("job_title_label")?,
        position_kind_label: row.try_get("position_kind_label")?,
        hire_date: row.try_get("hire_date")?,
        exit_date: row.try_get("exit_date")?,
        status: row.try_get("employment_status")?,
        status_since: row.try_get("status_since")?,
        leave_accrued: row.try_get("leave_accrued")?,
        leave_used: row.try_get("leave_used")?,
        leave_remaining: row.try_get("leave_remaining")?,
        home_branch_id: row.try_get("home_branch_id")?,
        home_branch_name: row.try_get("home_branch_name")?,
        home_branch_review_required: row.try_get("home_branch_review_required")?,
        register_review_required: row.try_get("register_review_required")?,
        identity_resolution_strategy: row.try_get("identity_resolution_strategy")?,
        identity_resolution_confidence: row.try_get("identity_resolution_confidence")?,
        identity_review_required: row.try_get("identity_review_required")?,
        identity_name_only_merge: row.try_get("identity_name_only_merge")?,
        contract_end_date: row.try_get("contract_end_date")?,
        employment_type: row.try_get("employment_type")?,
        expected_return_date: row.try_get("expected_return_date")?,
        work_email: row.try_get("work_email")?,
        next_event: match row.try_get::<Option<Uuid>, _>("next_event_id")? {
            Some(id) => Some(EmployeeNextEvent {
                id,
                event_type: row.try_get("next_event_type")?,
                effective_date: row.try_get("next_event_date")?,
            }),
            None => None,
        },
        failed_event: match row.try_get::<Option<Uuid>, _>("failed_event_id")? {
            Some(id) => {
                let event_type: String = row.try_get("failed_event_type")?;
                // What refuses an exit tells why the person leaves (only a dismissal meets a protected period),
                // so the staff list and the card name no cause; the history does, to whoever reads the reason.
                let failure_code = if event_type == "TERMINATE" {
                    "exit_not_applied".to_owned()
                } else {
                    row.try_get("failed_event_code")?
                };
                Some(EmployeeFailedEvent {
                    id,
                    event_type,
                    effective_date: row.try_get("failed_event_date")?,
                    failure_code,
                })
            }
            None => None,
        },
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

/// The columns [`employee_from_row`] decodes. The current-person view resolves the legal name.
pub const EMPLOYEE_ROW_SELECT: &str = concat!(
    "SELECT e.id, e.company, e.name, console_employee_person(e.org_id,e.id) AS person_id, e.employee_number, e.org_unit, e.org_unit_id, e.job, e.position, e.worksite_name, e.worksite_address, to_char(e.hire_on, 'YYYY-MM-DD') AS hire_date, to_char(e.exit_on, 'YYYY-MM-DD') AS exit_date, entity_employment_status_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) AS employment_status, e.leave_accrued::TEXT AS leave_accrued, e.leave_used::TEXT AS leave_used, e.leave_remaining::TEXT AS leave_remaining, b.id AS home_branch_id, b.name AS home_branch_name, e.identity_resolution_strategy, e.identity_resolution_confidence, ",
    crate::identity_review_sql!(),
    " AS identity_review_required, e.identity_name_only_merge, e.work_email, e.created_at, e.updated_at, ea.legal_entity_id, ea.workplace_id, p.contract_end_date::TEXT AS contract_end_date, p.employment_type, lr.expected_return_date, ss.status_since, ne.id AS next_event_id, ne.event_type AS next_event_type, ne.effective_date AS next_event_date, fe.id AS failed_event_id, fe.event_type AS failed_event_type, fe.effective_date AS failed_event_date, fe.failure_code AS failed_event_code",
    ", ",
    crate::register_review_sql!(),
    " AS register_review_required, cp.employee_id IS NULL AS home_branch_review_required, ",
    crate::classification_labels_sql!()
);

/// The grade, job title and position kind in effect, each from its own catalog entry. The free-text `position` is the
/// job title's text twin (an import or a free-text promotion writes only it), so it stands in when no catalog title is
/// set, as the profile read does; a position kind never shows as the job title.
#[macro_export]
macro_rules! classification_labels_sql {
    () => {
        "(SELECT t.label FROM job_titles t WHERE t.org_id = e.org_id AND t.id = e.grade_id) AS grade_label, \
         COALESCE((SELECT NULLIF(btrim(t.label), '') FROM job_titles t WHERE t.org_id = e.org_id AND t.id = e.job_title_id), \
                  NULLIF(btrim(e.position), '')) AS job_title_label, \
         (SELECT t.label FROM job_titles t WHERE t.org_id = e.org_id AND t.id = e.position_kind_id) AS position_kind_label"
    };
}

impl HrService {
    pub async fn list_employees(
        &self,
        principal: Principal,
        query: EmployeeListQuery,
    ) -> Result<EmployeePage, HrError> {
        // AX-5: the reader sees the people inside its grant set (a legacy
        // branch role, the people homed in its branches).
        let reach = hr_reach_in(&principal, Feature::EmployeeDirectoryRead, Tier::Branch)?;
        record_hr_read("employees");
        let org = principal.org_id;
        let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
        let paging =
            RosterPaging::from_query(query.sort.as_deref(), query.cursor.as_deref(), query.offset)?;
        let offset = match paging {
            RosterPaging::Offset(offset) => offset,
            RosterPaging::Keyset { .. } => 0,
        };
        let mut filters =
            EmployeeListFilters::from_query(&query, &principal.branch_scope)?.with_reach(reach);

        let stamped = query.with_roster_stamp == Some(true);
        let (items, total, next_cursor, roster_stamp) = with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
        Box::pin(async move {
            filters.load_visibility(tx, &principal, Feature::EmployeeDirectoryRead).await?;
            let (total, roster_stamp) = if stamped {
                // The number and identity confirmed must come from the same statement.
                let ids: Vec<Uuid> = counted_employees("SELECT e.id", &filters)
                    .push(" ORDER BY e.id").build_query_scalar().fetch_all(tx.as_mut()).await?;
                let stamp = crate::lifecycle::bulk_selection::roster_stamp(&principal, &ids);
                (i64::try_from(ids.len()).map_err(|_| HrError::internal("roster too large"))?, Some(stamp))
            } else {
                let total: i64 = counted_employees("SELECT count(*)", &filters)
                    .build_query_scalar().fetch_one(tx.as_mut()).await?;
                (total, None)
            };

            let (mut rows, keyset) = match &paging {
                RosterPaging::Offset(offset) => {
                    let mut rows = sqlx::QueryBuilder::new("");
                    read_as_of::push_employee_row_select(&mut rows, filters.as_of);
                    push_filtered_from(&mut rows, &filters);
                    rows.push(" ORDER BY e.company ASC, e.name ASC, e.source_sheet ASC, e.source_row ASC, e.id ASC LIMIT ");
                    rows.push_bind(limit);
                    rows.push(" OFFSET ");
                    rows.push_bind(*offset);
                    (rows.build().fetch_all(tx.as_mut()).await?, None)
                }
                RosterPaging::Keyset { sort, after } => {
                    // Search, chosung, and register-gap filters need the canonical name or birth date in their predicates.
                    let lookup_name = sort.by_name()
                        && filters.search.is_none()
                        && filters.chosung_range.is_none()
                        && filters.register_review_required.is_none();
                    let expression = if lookup_name {
                        "person.name"
                    } else {
                        sort.expr_for(filters.as_of.is_some())
                    };
                    let select = format!("WITH page AS MATERIALIZED (SELECT e.org_id, e.id, {expression} AS sort_value");
                    let mut rows = cursor_employees(&select, &filters, lookup_name);
                    if let Some(after) = after {
                        sort.push_after(&mut rows, after, expression);
                    }
                    sort.push_order(&mut rows);
                    // One extra row tells whether a next page exists.
                    rows.push(" LIMIT ");
                    rows.push_bind(limit + 1);
                    rows.push(") ");
                    read_as_of::push_employee_row_select(&mut rows, filters.as_of);
                    rows.push(", page.sort_value");
                    push_page_details(&mut rows, filters.as_of);
                    sort.push_order(&mut rows);
                    (rows.build().fetch_all(tx.as_mut()).await?, Some(*sort))
                }
            };
            let page_rows = usize::try_from(limit).unwrap_or(1);
            let next_cursor = match keyset {
                Some(sort) if rows.len() > page_rows => {
                    rows.truncate(page_rows);
                    let last = rows.last().ok_or_else(|| HrError::internal("empty keyset page"))?;
                    Some(RosterCursor { sort, value: last.try_get("sort_value")?, id: last.try_get("id")? }.encode())
                }
                _ => None,
            };
            let employees = rows
                .into_iter()
                .map(employee_from_row)
                .collect::<Result<Vec<_>, _>>()?;
            let subjects = employees.iter().map(|item| item.id).collect::<Vec<_>>();
            let mut custom_fields = crate::roster_field::values::load_employee_custom_fields_batch(
                tx,
                *org.as_uuid(),
                &subjects,
            )
            .await?;
            let items = employees
                .into_iter()
                .map(|employee| {
                    let fields = custom_fields.remove(&employee.id).unwrap_or_default();
                    EmployeeListItem {
                        employee,
                        custom_fields: fields,
                    }
                })
                .collect::<Vec<_>>();
            let me = actor_employee_id(tx, &principal).await?;
            let meta = match filters.as_of {
                Some(as_of) => json!({ "as_of": as_of.to_string() }),
                None => json!({}),
            };
            let event = access_event(&principal, DirectoryAccess::List, &subjects, me, meta)?;
            Ok(((items, total, next_cursor, roster_stamp), vec![event]))
        })
    })
    .await?;

        Ok(EmployeePage {
            roster_stamp,
            items,
            total,
            limit,
            offset,
            next_cursor,
        })
    }
}
