// SPDX-License-Identifier: LicenseRef-Proprietary
//! `GET /api/v1/employees/{id}/corrections`: field-level master-data correction ledger read.

use console_kernel_core::KernelError;
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::authz::{authorize_hr_person, hr_may_person, hr_reach};
use crate::directory::access_log::{DirectoryAccess, access_event, actor_employee_id};
use crate::metrics::record_hr_read;
use crate::{HrError, HrService};

/// Default number of correction rows per page.
pub const DEFAULT_CORRECTIONS_PAGE: i64 = 50;
/// Maximum number of correction rows per page.
pub const MAX_CORRECTIONS_PAGE: i64 = 200;

/// Fields holding restricted personal data or wages that non-managers cannot inspect.
const SENSITIVE_FIELDS: &[&str] = &[
    "base_pay",
    "pay_unit",
    "phone",
    "birth_date",
    "address",
    "personal_email",
    "emergency_contacts",
];

#[derive(Debug, Default, Deserialize)]
pub struct EmployeeCorrectionsQuery {
    pub limit: Option<i64>,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EmployeeCorrectionItem {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub field: String,
    pub before: Option<Value>,
    pub after: Value,
    pub reason_code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub actor_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change_request_id: Option<Uuid>,
    pub review_required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batch_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub import_run_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub recorded_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EmployeeCorrectionPage {
    pub items: Vec<EmployeeCorrectionItem>,
    pub next_cursor: Option<String>,
}

fn invalid_cursor() -> HrError {
    HrError::validation("cursor is not a cursor this corrections ledger returned")
}

/// Encodes `(recorded_at, id)` as `<unix nanos>~<uuid>`.
#[must_use]
pub fn encode_corrections_cursor(recorded_at: OffsetDateTime, id: Uuid) -> String {
    format!("{}~{id}", recorded_at.unix_timestamp_nanos())
}

fn parse_page(
    query: &EmployeeCorrectionsQuery,
) -> Result<(i64, Option<(OffsetDateTime, Uuid)>), HrError> {
    let limit = query
        .limit
        .unwrap_or(DEFAULT_CORRECTIONS_PAGE)
        .clamp(1, MAX_CORRECTIONS_PAGE);
    let before = query
        .cursor
        .as_deref()
        .map(str::trim)
        .filter(|raw| !raw.is_empty())
        .map(|raw| {
            let (nanos, id) = raw.split_once('~').ok_or_else(invalid_cursor)?;
            let at = nanos
                .parse::<i128>()
                .ok()
                .and_then(|n| OffsetDateTime::from_unix_timestamp_nanos(n).ok())
                .ok_or_else(invalid_cursor)?;
            let uuid = Uuid::parse_str(id).map_err(|_| invalid_cursor())?;
            Ok::<_, HrError>((at, uuid))
        })
        .transpose()?;
    Ok((limit, before))
}

fn redact_for_reader(mut item: EmployeeCorrectionItem) -> EmployeeCorrectionItem {
    if SENSITIVE_FIELDS.contains(&item.field.as_str()) {
        if item.before.is_some() {
            item.before = Some(json!(null));
        }
        item.after = json!(null);
        item.note = None;
    }
    item
}

impl HrService {
    /// Reads an employee's append-only field correction ledger, newest first, with audit logging.
    pub async fn employee_corrections(
        &self,
        principal: Principal,
        employee_id: Uuid,
        query: EmployeeCorrectionsQuery,
    ) -> Result<EmployeeCorrectionPage, HrError> {
        hr_reach(&principal, Feature::EmployeeDirectoryRead)?;
        let (limit, before) = parse_page(&query)?;
        record_hr_read("employee_corrections");
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        let reader = principal.clone();

        let (mut items, manager) = with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                authorize_hr_person(tx, &reader, Feature::EmployeeDirectoryRead, employee_id)
                    .await?;
                let manager =
                    hr_may_person(tx, &reader, Feature::EmployeeDirectoryManage, employee_id)
                        .await?;
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM employees WHERE org_id = $1 AND id = $2)",
                )
                .bind(org_uuid)
                .bind(employee_id)
                .fetch_one(tx.as_mut())
                .await?;
                if !exists {
                    return Err(HrError::from_kernel(KernelError::not_found(
                        "employee not found",
                    )));
                }
                let rows = sqlx::query(
                    "SELECT c.id, c.employee_id, c.field, c.old_value, c.new_value, \
                            c.reason_code, c.note, c.corrected_by, p.display_name AS actor_name, \
                            c.change_request_id, c.review_required, c.batch_id, c.import_run_id, \
                            c.created_at \
                     FROM employee_corrections c \
                     LEFT JOIN person_accounts_current p \
                       ON p.org_id = c.org_id AND p.id = c.corrected_by \
                     WHERE c.org_id = $1 AND c.employee_id = $2 \
                       AND ($3::timestamptz IS NULL OR (c.created_at, c.id) < ($3, $4)) \
                     ORDER BY c.created_at DESC, c.id DESC \
                     LIMIT $5",
                )
                .bind(org_uuid)
                .bind(employee_id)
                .bind(before.map(|(at, _)| at))
                .bind(before.map(|(_, id)| id))
                .bind(limit + 1)
                .fetch_all(tx.as_mut())
                .await?;
                let mut items = Vec::with_capacity(rows.len());
                for row in rows {
                    items.push(EmployeeCorrectionItem {
                        id: row.try_get("id")?,
                        employee_id: row.try_get("employee_id")?,
                        field: row.try_get("field")?,
                        before: row.try_get("old_value")?,
                        after: row.try_get("new_value")?,
                        reason_code: row.try_get("reason_code")?,
                        note: row.try_get("note")?,
                        actor_id: row.try_get("corrected_by")?,
                        actor_name: row.try_get("actor_name")?,
                        change_request_id: row.try_get("change_request_id")?,
                        review_required: row.try_get("review_required")?,
                        batch_id: row.try_get("batch_id")?,
                        import_run_id: row.try_get("import_run_id")?,
                        recorded_at: row.try_get("created_at")?,
                    });
                }
                let me = actor_employee_id(tx, &reader).await?;
                let event = access_event(
                    &reader,
                    DirectoryAccess::Detail,
                    &[employee_id],
                    me,
                    json!({ "surface": "corrections_ledger" }),
                )?;
                Ok(((items, manager), vec![event]))
            })
        })
        .await?;

        let page_rows = usize::try_from(limit).unwrap_or(1);
        let next_cursor = if items.len() > page_rows {
            items.truncate(page_rows);
            items
                .last()
                .map(|last| encode_corrections_cursor(last.recorded_at, last.id))
        } else {
            None
        };
        if !manager {
            items = items.into_iter().map(redact_for_reader).collect();
        }
        Ok(EmployeeCorrectionPage { items, next_cursor })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn cursor_round_trips_and_clamps_limits() {
        let at = OffsetDateTime::from_unix_timestamp_nanos(1_790_000_000_555_000_000).unwrap();
        let id = Uuid::from_u128(42);
        let q = EmployeeCorrectionsQuery {
            limit: Some(999),
            cursor: Some(encode_corrections_cursor(at, id)),
        };
        let (limit, before) = parse_page(&q).unwrap();
        assert_eq!(limit, MAX_CORRECTIONS_PAGE);
        assert_eq!(before, Some((at, id)));

        let bad = EmployeeCorrectionsQuery {
            limit: None,
            cursor: Some("malformed".into()),
        };
        assert!(parse_page(&bad).is_err());
    }

    #[test]
    fn reader_redaction_clears_sensitive_fields_only() {
        let at = OffsetDateTime::UNIX_EPOCH;
        let base_pay = EmployeeCorrectionItem {
            id: Uuid::nil(),
            employee_id: Uuid::nil(),
            field: "base_pay".into(),
            before: Some(json!("3000000")),
            after: json!("3500000"),
            reason_code: "PAY_FIX".into(),
            note: Some("private note".into()),
            actor_id: Uuid::nil(),
            actor_name: Some("HR".into()),
            change_request_id: None,
            review_required: false,
            batch_id: None,
            import_run_id: None,
            recorded_at: at,
        };
        let redacted = redact_for_reader(base_pay);
        assert_eq!(redacted.before, Some(json!(null)));
        assert_eq!(redacted.after, json!(null));
        assert_eq!(redacted.note, None);

        let name = EmployeeCorrectionItem {
            field: "name".into(),
            before: Some(json!("Old")),
            after: json!("New"),
            note: Some("typo".into()),
            ..redacted
        };
        let kept = redact_for_reader(name);
        assert_eq!(kept.before, Some(json!("Old")));
        assert_eq!(kept.after, json!("New"));
        assert_eq!(kept.note.as_deref(), Some("typo"));
    }
}
