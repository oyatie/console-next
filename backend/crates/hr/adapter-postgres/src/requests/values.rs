// SPDX-License-Identifier: LicenseRef-Proprietary
//! `GET /change-requests/{id}/values`: what an open correction request changes, each value before
//! and after. Whoever may decide it reads an address, a birth date, a phone number and a personal
//! e-mail in full, because the decision is about them; anybody else who sees the request, and
//! everybody once it is closed, reads them masked. The access record commits before a full value is
//! read: one for the request, whatever it holds, and one for each such value. A request for another pay
//! is decided, and its amounts are read, with the payroll right; what the worker register keeps for the
//! whole company is shown without its old value to a narrower right. Opening a request again counts once
//! in the hour; past the limit whoever decides reads masked values too, and from when on they are shown again.

use console_hr_domain::profile::mask::RevealField;
use console_hr_domain::requests::{ChangeRequestDecision, ChangeRequestKind, check_close};
use console_platform_authz::{Feature, Principal};
use console_platform_db::{with_audits, with_org_conn};
use http::StatusCode;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::types::Json;
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::decide::not_found;
use super::{ChangeRequestResponse, refusal};
use crate::authz::{authorize_hr_org_wide, hr_reach, person_in_reach};
use crate::corrections::{ledger_value, only_in_register, read_employee};
use crate::directory::access_log::{DirectoryAccess, access_event, actor_employee_id};
use crate::pay_right::{is_pay_field, may_read_pay, pay_changeable};
use crate::rrn::govern::one_at_a_time;
use crate::{HrError, HrService};

#[derive(Serialize)]
pub struct RequestedChange {
    pub field: String,
    /// What the record holds now; absent where the reader may not decide or may not read it in the
    /// worker register, and once the request is closed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Value>,
    pub after: Value,
}

#[derive(Serialize)]
pub struct RequestedChanges {
    pub changes: Vec<RequestedChange>,
    /// Set when whoever decides has opened as many requests as an hour allows: the values are masked
    /// until then.
    #[serde(
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub readable_at: Option<OffsetDateTime>,
}

impl std::fmt::Debug for RequestedChanges {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RequestedChanges({})", self.changes.len())
    }
}

/// The classes a decision shows in full; an identity number and an account stay behind the passkey.
fn shown_to_decide(field: &str) -> Option<RevealField> {
    RevealField::from_column(field).filter(|class| {
        matches!(
            class,
            RevealField::Address
                | RevealField::BirthDate
                | RevealField::Phone
                | RevealField::PersonalEmail
        )
    })
}

pub(super) fn masked(field: &str, value: Value) -> Value {
    match RevealField::from_column(field) {
        Some(class) if !value.is_null() => {
            let text = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            Value::String(class.masked(&text))
        }
        _ => value,
    }
}

/// Requests one person may open to decide in an hour: a whole day's corrections of a large company.
const OPENED_PER_HOUR: i64 = 300;

/// When `principal` may read another request's values, or `None` while this one may be read.
async fn readable_at(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    request_id: Uuid,
) -> Result<Option<OffsetDateTime>, HrError> {
    one_at_a_time(tx, principal).await?;
    Ok(sqlx::query_scalar(
        "SELECT min(last) + interval '1 hour' FROM ( \
           SELECT after_snap->>'change_request_id' AS request, max(created_at) AS last FROM audit_events \
            WHERE org_id = $1 AND actor = $2 AND action = 'employee.field_reveal' \
              AND after_snap ? 'change_request_id' AND created_at > now() - interval '1 hour' \
            GROUP BY 1) opened \
         HAVING count(*) >= $4 AND NOT bool_or(request = $3::text)",
    )
    .bind(principal.org_id.as_uuid())
    .bind(principal.user_id.as_uuid())
    .bind(request_id)
    .bind(OPENED_PER_HOUR)
    .fetch_optional(tx.as_mut())
    .await?)
}

/// Refuses the approval of a correction whose values are masked for `principal` at the moment. Whether
/// they have opened it is the page's rule: a decision does not say yet which values it was made on.
pub(super) async fn readable_to_approve(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    request: &ChangeRequestResponse,
) -> Result<(), HrError> {
    let shown = request.payload["changes"]
        .as_object()
        .is_some_and(|changes| changes.keys().any(|field| shown_to_decide(field).is_some()));
    if shown && readable_at(tx, principal, request.id).await?.is_some() {
        return Err(refusal(
            StatusCode::TOO_MANY_REQUESTS,
            "change_request_values_masked",
            "the values of this request are masked for you until the hourly limit has passed",
        ));
    }
    Ok(())
}

type Asked = (Uuid, Uuid, Option<Uuid>, String, Vec<String>);

impl HrService {
    pub async fn change_request_values(
        &self,
        principal: Principal,
        request_id: Uuid,
    ) -> Result<RequestedChanges, HrError> {
        let reach = hr_reach(&principal, Feature::EmployeeDirectoryManage).ok();
        let whole_company =
            authorize_hr_org_wide(&principal, Feature::EmployeeDirectoryManage).is_ok();
        let me = *principal.user_id.as_uuid();
        let org = principal.org_id;
        let (decides, pay_open, readable_at) =
            with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
                Box::pin(async move {
                    // The fields only: a value is read once its access record stands.
                    let (subject, filed_by, assignee, status, fields): Asked = sqlx::query_as(
                        "SELECT subject_id, requested_by, assignee_user_id, status, \
                            ARRAY(SELECT jsonb_object_keys(payload->'changes')) \
                       FROM change_requests \
                      WHERE org_id = $1 AND id = $2 AND kind = 'PROFILE_CORRECTION' \
                        AND jsonb_typeof(payload->'changes') = 'object'",
                    )
                    .bind(org.as_uuid())
                    .bind(request_id)
                    .fetch_optional(tx.as_mut())
                    .await?
                    .ok_or_else(not_found)?;
                    let hr = match &reach {
                        Some(reach) => person_in_reach(tx, reach, subject).await?,
                        None => false,
                    };
                    let named = assignee == Some(me);
                    if !hr && !named && filed_by != me {
                        return Err(not_found());
                    }
                    let pays = fields.iter().any(|field| is_pay_field(field));
                    let pay_open =
                        !pays || filed_by == me || may_read_pay(tx, &principal, subject).await?;
                    let pay_decided =
                        !pays || !pay_changeable(tx, &principal, &[subject]).await?.is_empty();
                    let decides = pay_open
                        && pay_decided
                        && ChangeRequestKind::ProfileCorrection.reviewer(hr, named)
                        && check_close(
                            &status,
                            filed_by,
                            assignee,
                            me,
                            ChangeRequestDecision::Apply,
                        )
                        .is_ok();
                    let shown: Vec<_> = fields
                        .iter()
                        .filter(|_| decides)
                        .filter_map(|field| shown_to_decide(field))
                        .collect();
                    let readable_at = if shown.is_empty() {
                        None
                    } else {
                        readable_at(tx, &principal, request_id).await?
                    };
                    let own = actor_employee_id(tx, &principal).await?;
                    let read = |access, details| {
                        access_event(&principal, access, &[subject], own, details)
                    };
                    let mut events = vec![read(
                        DirectoryAccess::Detail,
                        json!({ "view": "change_request", "change_request_id": request_id }),
                    )?];
                    for class in shown.into_iter().filter(|_| readable_at.is_none()) {
                        events.push(read(
                            DirectoryAccess::FieldReveal,
                            json!({ "field": class, "change_request_id": request_id }),
                        )?);
                    }
                    Ok(((decides, pay_open, readable_at), events))
                })
            })
            .await?;
        with_org_conn::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let (subject, status, Json(asked)): (Uuid, String, Json<Map<String, Value>>) =
                    sqlx::query_as(
                        "SELECT subject_id, status, payload->'changes' FROM change_requests \
                          WHERE org_id = $1 AND id = $2",
                    )
                    .bind(org.as_uuid())
                    .bind(request_id)
                    .fetch_one(tx.as_mut())
                    .await?;
                // Decided since the check above: the record holds the answer now, not the question.
                let stored = if decides && readable_at.is_none() && status == "OPEN" {
                    Some(read_employee(tx, *org.as_uuid(), subject).await?)
                } else {
                    None
                };
                let changes = asked
                    .into_iter()
                    .map(|(field, after)| {
                        let before = stored
                            .as_ref()
                            .filter(|_| whole_company || !only_in_register(&field))
                            .map(|record| ledger_value(&field, record.current(&field)));
                        // A pay the reader may not see is a change without its amounts.
                        let after = if pay_open || !is_pay_field(&field) {
                            after
                        } else {
                            Value::Null
                        };
                        if stored.is_some() && shown_to_decide(&field).is_some() {
                            return RequestedChange {
                                field,
                                before,
                                after,
                            };
                        }
                        RequestedChange {
                            before: before.map(|value| masked(&field, value)),
                            after: masked(&field, after),
                            field,
                        }
                    })
                    .collect();
                Ok(RequestedChanges {
                    changes,
                    readable_at: readable_at.filter(|_| status == "OPEN"),
                })
            })
        })
        .await
    }
}
