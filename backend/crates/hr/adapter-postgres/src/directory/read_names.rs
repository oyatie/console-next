// SPDX-License-Identifier: LicenseRef-Proprietary
//! `GET /api/v1/employees/names`: whom the holder of a line works on. An exit, an appointment or a
//! salary account is about a person, so the line brings the name, the number and the place of the
//! people at its own scope and nothing else of their record. Cedar decides the people by that line
//! alone: another line's wider scope adds nobody here.

use console_platform_authz::Principal;
use console_platform_authz::access::cedar::{PAST_PEOPLE_NAMES, PEOPLE_NAMES};
use console_platform_authz::cedar_pbac::visible::load_facts;
use console_platform_db::with_audits;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{FromRow, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::assignment_lateral;
use crate::bank_account::out_of_scope;
use crate::directory::access_log::{DirectoryAccess, access_event, actor_employee_id};
use crate::metrics::record_hr_read;
use crate::paging::{DEFAULT_LIMIT, MAX_LIMIT};
use crate::{HrError, HrService};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeopleNamesQuery {
    pub employee_id: Option<Uuid>,
    /// Part of the name or the employee number.
    pub search: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct PersonName {
    pub id: Uuid,
    pub name: String,
    pub employee_number: Option<String>,
    pub company: String,
    pub worksite_name: Option<String>,
    pub org_unit: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PeopleNamesPage {
    pub items: Vec<PersonName>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

impl HrService {
    pub async fn people_names(
        &self,
        principal: Principal,
        query: PeopleNamesQuery,
    ) -> Result<PeopleNamesPage, HrError> {
        record_hr_read("employee_names");
        let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
        let offset = query.offset.unwrap_or(0).max(0);
        let search = query.search.as_deref().map(str::trim);
        let pattern = search
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", crate::scope_sql::escape_like(s)));
        with_audits::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                let facts = load_facts(tx, principal.org_id, *principal.user_id.as_uuid())
                    .await
                    .map_err(HrError::from_kernel)?;
                let undecided = |e| HrError::internal(format!("names decision unavailable: {e}"));
                if facts
                    .permitted_nodes(PEOPLE_NAMES)
                    .map_err(undecided)?
                    .is_empty()
                {
                    return Err(out_of_scope());
                }
                let current = facts.visible_employees(PEOPLE_NAMES).map_err(undecided)?;
                let past = facts
                    .visible_employees(PAST_PEOPLE_NAMES)
                    .map_err(undecided)?;
                let within = |q: &mut QueryBuilder<Postgres>| {
                    q.push(" FROM person_employees_current e");
                    q.push(assignment_lateral!());
                    q.push(" WHERE e.org_id = ");
                    q.push_bind(*principal.org_id.as_uuid());
                    // Who has left is named only to the line whose work goes on after the exit.
                    q.push(" AND CASE entity_employment_status_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) WHEN 'EXITED' THEN ");
                    past.push(q);
                    q.push(" ELSE ");
                    current.push(q);
                    q.push(" END");
                    if let Some(id) = query.employee_id {
                        q.push(" AND e.id = ");
                        q.push_bind(id);
                    }
                    if let Some(pattern) = &pattern {
                        q.push(" AND (e.name ILIKE ");
                        q.push_bind(pattern.clone());
                        q.push(" ESCAPE '\\' OR e.employee_number ILIKE ");
                        q.push_bind(pattern.clone());
                        q.push(" ESCAPE '\\')");
                    }
                };
                let mut count = QueryBuilder::new("SELECT count(*)");
                within(&mut count);
                let total = count.build_query_scalar().fetch_one(tx.as_mut()).await?;
                let mut page = QueryBuilder::new(
                    "SELECT e.id, e.name, e.employee_number, e.company, e.worksite_name, e.org_unit",
                );
                within(&mut page);
                page.push(" ORDER BY e.company ASC, e.name ASC, e.id ASC LIMIT ");
                page.push_bind(limit);
                page.push(" OFFSET ");
                page.push_bind(offset);
                let items: Vec<PersonName> = page.build_query_as().fetch_all(tx.as_mut()).await?;
                let subjects: Vec<Uuid> = items.iter().map(|p| p.id).collect();
                let me = actor_employee_id(tx, &principal).await?;
                let event = access_event(
                    &principal,
                    DirectoryAccess::List,
                    &subjects,
                    me,
                    json!({ "view": "names" }),
                )?;
                Ok((PeopleNamesPage { items, total, limit, offset }, vec![event]))
            })
        })
        .await
    }
}
