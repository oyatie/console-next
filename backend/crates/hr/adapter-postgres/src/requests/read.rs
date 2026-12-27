//! `GET /change-requests`: HR sees the org's requests (optionally only those
//! named to it, or open to the role); everyone else sees only the requests it
//! filed ("Waiting") or is named on (`assignee=me`: its requests for
//! explanation). A correction carries the values it asks for, so HR's page is
//! a list read of the people its corrections are about.

use console_hr_domain::requests::{ChangeRequestDecision, ChangeRequestKind, check_close};
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use serde_json::json;
use sqlx::postgres::PgRow;
use sqlx::{Postgres, QueryBuilder, Row};
use uuid::Uuid;

use super::{ChangeRequestListQuery, ChangeRequestPage, ChangeRequestResponse};
use crate::authz::{hr_reach, push_subject_in_reach};
use crate::directory::access_log::{DirectoryAccess, access_event, actor_employee_id};
use crate::metrics::record_hr_read;
use crate::paging::{DEFAULT_LIMIT, MAX_LIMIT};
use crate::pay_right::{asks_for_pay, pay_changeable, pay_readable};
use crate::{HrError, HrService};

/// The `change_requests` columns [`change_request_from_row`] reads, as a
/// literal so statements can `concat!` it.
#[macro_export]
macro_rules! change_request_columns {
    () => {
        "id, kind, subject_type, subject_id, payload, reason_code, note, requested_by, \
         assignee_role, assignee_user_id, status, decided_by, decision_reason_code, \
         decision_note, created_at, decided_at"
    };
}

pub fn change_request_from_row(row: &PgRow) -> Result<ChangeRequestResponse, HrError> {
    let kind: String = row.try_get("kind")?;
    Ok(ChangeRequestResponse {
        id: row.try_get("id")?,
        // Create returns to its requester; decision returns a closed row. List reads set the actor's result below.
        can_review: false,
        review_required: ChangeRequestKind::parse(&kind)
            .map(ChangeRequestKind::review_required)
            .unwrap_or(false),
        kind,
        subject_type: row.try_get("subject_type")?,
        subject_id: row.try_get("subject_id")?,
        subject_name: row.try_get("subject_name").ok().flatten(),
        subject_number: row.try_get("subject_number").ok().flatten(),
        payload: row.try_get("payload")?,
        reason_code: row.try_get("reason_code")?,
        note: row.try_get("note")?,
        requested_by: row.try_get("requested_by")?,
        assignee_role: row.try_get("assignee_role")?,
        assignee_user_id: row.try_get("assignee_user_id")?,
        status: row.try_get("status")?,
        decided_by: row.try_get("decided_by")?,
        decision_reason_code: row.try_get("decision_reason_code")?,
        decision_note: row.try_get("decision_note")?,
        created_at: row.try_get("created_at")?,
        decided_at: row.try_get("decided_at")?,
    })
}

pub(super) async fn hydrate_subject_meta(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_id: Uuid,
    cr: &mut ChangeRequestResponse,
) -> Result<(), HrError> {
    let row: Option<(Option<String>, Option<String>)> = match cr.subject_type.as_str() {
        "EMPLOYEE" => {
            sqlx::query_as(
                "SELECT COALESCE(console_employee_facts(org_id, id)->>'legal_name', name), \
                        employee_number \
                 FROM person_employees_current WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(cr.subject_id)
            .fetch_optional(tx.as_mut())
            .await?
        }
        "USER_ACCOUNT" => {
            sqlx::query_as(
                "SELECT display_name, NULL::text FROM person_accounts_current \
                 WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(cr.subject_id)
            .fetch_optional(tx.as_mut())
            .await?
        }
        "BRANCH" => {
            sqlx::query_as("SELECT name, NULL::text FROM branches WHERE org_id = $1 AND id = $2")
                .bind(org_id)
                .bind(cr.subject_id)
                .fetch_optional(tx.as_mut())
                .await?
        }
        _ => None,
    };
    if let Some((name, number)) = row {
        cr.subject_name = name;
        cr.subject_number = number;
    }
    Ok(())
}

impl HrService {
    pub async fn list_change_requests(
        &self,
        principal: Principal,
        query: ChangeRequestListQuery,
    ) -> Result<ChangeRequestPage, HrError> {
        // No reader preflight: outside HR the rows are the caller's own (filed
        // or named to it), so a named handler without directory access still
        // finds the request for explanation it must answer.
        record_hr_read("change_requests");
        // AX-5: HR sees the requests about the people inside its grant set.
        let reach = hr_reach(&principal, Feature::EmployeeDirectoryManage).ok();
        let hr = reach.is_some();
        let assignee = match query.assignee.as_deref().map(str::trim) {
            None | Some("") => None,
            Some("me") => Some("me".to_owned()),
            Some("role") if hr => Some("role".to_owned()),
            Some("role") => {
                return Err(HrError::from_kernel(
                    console_kernel_core::KernelError::forbidden(
                        "only HR lists the requests open to the role",
                    ),
                ));
            }
            Some(_) => return Err(HrError::validation("assignee must be me or role")),
        };
        let filed_only = match query.requester.as_deref().map(str::trim) {
            None | Some("") => false,
            Some("me") => true,
            Some(_) => return Err(HrError::validation("requester must be me")),
        };
        let status = match query.status.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(value @ ("OPEN" | "APPLIED" | "DECLINED" | "WITHDRAWN")) => Some(value.to_owned()),
            Some(_) => {
                return Err(HrError::validation(
                    "status must be OPEN, APPLIED, DECLINED or WITHDRAWN",
                ));
            }
        };
        let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
        let offset = query.offset.unwrap_or(0).max(0);
        let me = *principal.user_id.as_uuid();

        let org = principal.org_id;
        let (items, total) = with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let scoped_requests = || {
                    let mut sql = QueryBuilder::<Postgres>::new("WITH scoped_requests AS NOT MATERIALIZED (SELECT r.*, ");
                    if let Some(reach) = &reach {
                        push_subject_in_reach(&mut sql, reach, "r.");
                    } else {
                        sql.push("FALSE");
                    }
                    sql.push(" AS hr_in_reach FROM change_requests r) ");
                    sql
                };
                let push_filters = |builder: &mut QueryBuilder<Postgres>| {
                    builder.push(" WHERE TRUE AND (r.requested_by = ");
                    builder.push_bind(me);
                    builder.push(" OR r.assignee_user_id = ");
                    builder.push_bind(me);
                    builder.push(" OR r.hr_in_reach)");
                    if let Some(id) = query.id {
                        builder.push(" AND r.id = ");
                        builder.push_bind(id);
                    }
                    if filed_only {
                        builder.push(" AND r.requested_by = ");
                        builder.push_bind(me);
                    }
                    match assignee.as_deref() {
                        Some("me") => {
                            builder.push(" AND r.assignee_user_id = ");
                            builder.push_bind(me);
                        }
                        Some(_) => {
                            builder.push(" AND r.assignee_user_id IS NULL");
                        }
                        None => {}
                    }
                    if let Some(status) = status.clone() {
                        builder.push(" AND r.status = ");
                        builder.push_bind(status);
                    }
                };
                let mut count = scoped_requests();
                count.push("SELECT count(*) FROM scoped_requests r");
                push_filters(&mut count);
                let total: i64 = count.build_query_scalar().fetch_one(tx.as_mut()).await?;
                let mut rows = scoped_requests();
                rows.push(
                    "SELECT r.hr_in_reach, r.id, r.kind, r.subject_type, r.subject_id, r.payload, r.reason_code, \
                     r.note, r.requested_by, r.assignee_role, r.assignee_user_id, r.status, \
                     r.decided_by, r.decision_reason_code, r.decision_note, r.created_at, r.decided_at, \
                     CASE WHEN r.subject_type = 'EMPLOYEE' THEN \
                       COALESCE(console_employee_facts(e.org_id, e.id)->>'legal_name', e.name) \
                     WHEN r.subject_type = 'USER_ACCOUNT' THEN u.display_name \
                     WHEN r.subject_type = 'BRANCH' THEN b.name END AS subject_name, \
                     CASE WHEN r.subject_type = 'EMPLOYEE' THEN e.employee_number END AS subject_number \
                     FROM scoped_requests r \
                     LEFT JOIN person_employees_current e \
                       ON r.subject_type = 'EMPLOYEE' AND e.org_id = r.org_id AND e.id = r.subject_id \
                     LEFT JOIN person_accounts_current u \
                       ON r.subject_type = 'USER_ACCOUNT' AND u.org_id = r.org_id AND u.id = r.subject_id \
                     LEFT JOIN branches b \
                       ON r.subject_type = 'BRANCH' AND b.org_id = r.org_id AND b.id = r.subject_id",
                );
                push_filters(&mut rows);
                rows.push(" ORDER BY r.created_at DESC, r.id DESC LIMIT ");
                rows.push_bind(limit);
                rows.push(" OFFSET ");
                rows.push_bind(offset);
                let mut items = rows
                    .build()
                    .fetch_all(tx.as_mut())
                    .await?
                    .iter()
                    .map(|row| {
                        let mut request = change_request_from_row(row)?;
                        let hr_in_reach = row.try_get("hr_in_reach")?;
                        if let Ok(kind) = ChangeRequestKind::parse(&request.kind) {
                            request.can_review = kind.reviewer(hr_in_reach, request.assignee_user_id == Some(me))
                                && check_close(&request.status, request.requested_by, request.assignee_user_id, me, ChangeRequestDecision::Apply).is_ok();
                        }
                        Ok(request)
                    })
                    .collect::<Result<Vec<_>, HrError>>()?;
                let about_pay: Vec<Uuid> = (items.iter())
                    .filter(|r| r.subject_type == "EMPLOYEE" && asks_for_pay(&r.payload))
                    .map(|r| r.subject_id)
                    .collect();
                if !about_pay.is_empty() {
                    let readable = pay_readable(tx, &principal, &about_pay).await?;
                    let changeable = pay_changeable(tx, &principal, &about_pay).await?;
                    for request in items.iter_mut().filter(|r| asks_for_pay(&r.payload)) {
                        // What one asked for oneself is no news.
                        if request.requested_by != me && !readable.contains(&request.subject_id) {
                            request.withhold_pay();
                        }
                        request.can_review &= changeable.contains(&request.subject_id);
                    }
                }
                let mut corrected: Vec<Uuid> = items
                    .iter()
                    .filter(|r| r.kind == "PROFILE_CORRECTION" && r.subject_type == "EMPLOYEE")
                    .map(|r| r.subject_id)
                    .collect();
                corrected.sort_unstable();
                corrected.dedup();
                if !hr || corrected.is_empty() {
                    return Ok(((items, total), Vec::new()));
                }
                let me = actor_employee_id(tx, &principal).await?;
                let event = access_event(
                    &principal,
                    DirectoryAccess::List,
                    &corrected,
                    me,
                    json!({ "view": "change_requests" }),
                )?;
                Ok(((items, total), vec![event]))
            })
        })
        .await?;
        Ok(ChangeRequestPage {
            items,
            total,
            limit,
            offset,
        })
    }
}
