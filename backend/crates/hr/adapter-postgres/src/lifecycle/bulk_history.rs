// SPDX-License-Identifier: LicenseRef-Proprietary
//! `GET /api/v1/employees/lifecycle-events/bulk`: bulk appointment batch history with void eligibility.

use console_platform_authz::Principal;
use console_platform_db::with_org_conn;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use super::events_page::encode_events_cursor;
use crate::{HrError, HrService};

/// Default number of bulk batches per page.
pub const DEFAULT_BATCH_HISTORY_LIMIT: i64 = 50;
/// Maximum number of bulk batches per page.
pub const MAX_BATCH_HISTORY_LIMIT: i64 = 100;

#[derive(Debug, Default, Deserialize)]
pub struct BulkLifecycleHistoryQuery {
    pub limit: Option<i64>,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BulkLifecycleBatchSummary {
    pub batch_id: Uuid,
    pub event_type: String,
    pub effective_date: String,
    pub status: &'static str,
    pub total_count: i64,
    pub applied_count: i64,
    pub scheduled_count: i64,
    pub voided_count: i64,
    pub failed_count: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_by: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_by_name: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    pub voidable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub void_blocked_reason: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BulkLifecycleBatchPage {
    pub items: Vec<BulkLifecycleBatchSummary>,
    pub next_cursor: Option<String>,
}

fn invalid_cursor() -> HrError {
    HrError::validation("cursor is not a cursor this batch history returned")
}

fn parse_query(
    query: &BulkLifecycleHistoryQuery,
) -> Result<(i64, Option<(OffsetDateTime, Uuid)>), HrError> {
    let limit = query
        .limit
        .unwrap_or(DEFAULT_BATCH_HISTORY_LIMIT)
        .clamp(1, MAX_BATCH_HISTORY_LIMIT);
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

fn batch_status(
    total: i64,
    applied: i64,
    scheduled: i64,
    voided: i64,
    failed: i64,
) -> &'static str {
    if applied == 0 && scheduled == 0 && voided > 0 {
        "VOIDED"
    } else if total > 0 && failed == total {
        "FAILED"
    } else if scheduled > 0 && applied == 0 && voided == 0 && failed == 0 {
        "SCHEDULED"
    } else if voided > 0 || failed > 0 {
        "PARTIAL"
    } else {
        "APPLIED"
    }
}

fn void_eligibility(
    applied: i64,
    scheduled: i64,
    voided: i64,
    non_latest_applied: i64,
    unsupported_applied: i64,
) -> (bool, Option<&'static str>) {
    if applied + scheduled == 0 {
        return (
            false,
            Some(if voided > 0 {
                "already_voided"
            } else {
                "no_active_events"
            }),
        );
    }
    if unsupported_applied > 0 {
        return (false, Some("unsupported_event_type"));
    }
    if non_latest_applied > 0 {
        return (false, Some("superseded_by_later_event"));
    }
    (true, None)
}

impl HrService {
    /// Lists bulk lifecycle appointment batches newest first, with counts and void eligibility.
    pub async fn list_bulk_lifecycle_batches(
        &self,
        principal: Principal,
        query: BulkLifecycleHistoryQuery,
    ) -> Result<BulkLifecycleBatchPage, HrError> {
        let (limit, before) = parse_query(&query)?;
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        let rows = with_org_conn::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                super::action_refusals::require_bulk_permission(tx, &principal).await?;
                Ok(sqlx::query(
                    "WITH ev AS ( \
                       SELECT l.batch_id, l.event_type, l.effective_date, l.state, \
                              l.created_by, l.created_at, l.comment, \
                              EXISTS (SELECT 1 FROM employee_lifecycle_events v \
                                      WHERE v.org_id = l.org_id AND v.voids_event_id = l.id) AS voided, \
                              (SELECT x.id FROM employee_lifecycle_events x \
                               WHERE x.org_id = l.org_id AND x.employee_id = l.employee_id \
                                 AND x.state = 'APPLIED' AND x.event_type <> 'RESCIND' \
                                 AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events v \
                                                 WHERE v.org_id = x.org_id AND v.voids_event_id = x.id) \
                               ORDER BY x.created_at DESC, x.id DESC LIMIT 1) = l.id AS is_latest \
                       FROM employee_lifecycle_events l \
                       WHERE l.org_id = $1 AND l.batch_id IS NOT NULL AND l.event_type <> 'RESCIND' \
                     ), batches AS ( \
                       SELECT ev.batch_id, \
                              min(ev.event_type) AS event_type, \
                              min(ev.effective_date) AS effective_date, \
                              min(ev.created_at) AS created_at, \
                              (array_agg(ev.created_by ORDER BY ev.created_at ASC))[1] AS created_by, \
                              min(ev.comment) AS comment, \
                              count(*)::BIGINT AS total_count, \
                              count(*) FILTER (WHERE ev.state = 'APPLIED' AND NOT ev.voided)::BIGINT AS applied_count, \
                              count(*) FILTER (WHERE ev.state = 'SCHEDULED')::BIGINT AS scheduled_count, \
                              count(*) FILTER (WHERE ev.state = 'CANCELLED' OR ev.voided)::BIGINT AS voided_count, \
                              count(*) FILTER (WHERE ev.state = 'APPLY_FAILED')::BIGINT AS failed_count, \
                              count(*) FILTER (WHERE ev.state = 'APPLIED' AND NOT ev.voided AND NOT COALESCE(ev.is_latest, false))::BIGINT AS non_latest_applied, \
                              count(*) FILTER (WHERE ev.state = 'APPLIED' AND NOT ev.voided AND ev.event_type IN ('ONBOARD', 'TERMINATE', 'OFFBOARD', 'REHIRE'))::BIGINT AS unsupported_applied \
                       FROM ev GROUP BY ev.batch_id \
                     ) \
                     SELECT b.batch_id, b.event_type, b.effective_date, b.created_at, \
                            b.created_by, p.display_name AS created_by_name, b.comment, \
                            b.total_count, b.applied_count, b.scheduled_count, b.voided_count, \
                            b.failed_count, b.non_latest_applied, b.unsupported_applied \
                     FROM batches b \
                     LEFT JOIN person_accounts_current p \
                       ON p.org_id = $1 AND p.id = b.created_by \
                     WHERE ($2::timestamptz IS NULL OR (b.created_at, b.batch_id) < ($2, $3)) \
                     ORDER BY b.created_at DESC, b.batch_id DESC \
                     LIMIT $4",
                )
                .bind(org_uuid)
                .bind(before.map(|(at, _)| at))
                .bind(before.map(|(_, id)| id))
                .bind(limit + 1)
                .fetch_all(tx.as_mut())
                .await?)
            })
        })
        .await?;

        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            let total_count: i64 = row.try_get("total_count")?;
            let applied_count: i64 = row.try_get("applied_count")?;
            let scheduled_count: i64 = row.try_get("scheduled_count")?;
            let voided_count: i64 = row.try_get("voided_count")?;
            let failed_count: i64 = row.try_get("failed_count")?;
            let non_latest_applied: i64 = row.try_get("non_latest_applied")?;
            let unsupported_applied: i64 = row.try_get("unsupported_applied")?;
            let (voidable, void_blocked_reason) = void_eligibility(
                applied_count,
                scheduled_count,
                voided_count,
                non_latest_applied,
                unsupported_applied,
            );
            items.push(BulkLifecycleBatchSummary {
                batch_id: row.try_get("batch_id")?,
                event_type: row.try_get("event_type")?,
                effective_date: row.try_get("effective_date")?,
                status: batch_status(
                    total_count,
                    applied_count,
                    scheduled_count,
                    voided_count,
                    failed_count,
                ),
                total_count,
                applied_count,
                scheduled_count,
                voided_count,
                failed_count,
                created_by: row.try_get("created_by")?,
                created_by_name: row.try_get("created_by_name")?,
                created_at: row.try_get("created_at")?,
                comment: row.try_get("comment")?,
                voidable,
                void_blocked_reason,
            });
        }

        let page_rows = usize::try_from(limit).unwrap_or(1);
        let next_cursor = if items.len() > page_rows {
            items.truncate(page_rows);
            items
                .last()
                .map(|last| encode_events_cursor(last.created_at, last.batch_id))
        } else {
            None
        };
        Ok(BulkLifecycleBatchPage { items, next_cursor })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn batch_status_and_void_eligibility_classify_states_cleanly() {
        assert_eq!(batch_status(5, 5, 0, 0, 0), "APPLIED");
        assert_eq!(batch_status(5, 0, 5, 0, 0), "SCHEDULED");
        assert_eq!(batch_status(5, 0, 0, 5, 0), "VOIDED");
        assert_eq!(batch_status(5, 3, 0, 2, 0), "PARTIAL");
        assert_eq!(batch_status(5, 0, 0, 0, 5), "FAILED");

        assert_eq!(void_eligibility(3, 0, 0, 0, 0), (true, None));
        assert_eq!(void_eligibility(0, 4, 0, 0, 0), (true, None));
        assert_eq!(
            void_eligibility(0, 0, 3, 0, 0),
            (false, Some("already_voided"))
        );
        assert_eq!(
            void_eligibility(3, 0, 0, 1, 0),
            (false, Some("superseded_by_later_event"))
        );
        assert_eq!(
            void_eligibility(2, 0, 0, 0, 1),
            (false, Some("unsupported_event_type"))
        );
    }

    #[test]
    fn cursor_parses_and_clamps_limits() {
        let at = OffsetDateTime::from_unix_timestamp_nanos(1_790_000_000_000_000_000).unwrap();
        let id = Uuid::from_u128(9);
        let q = BulkLifecycleHistoryQuery {
            limit: Some(500),
            cursor: Some(encode_events_cursor(at, id)),
        };
        assert_eq!(
            parse_query(&q).unwrap(),
            (MAX_BATCH_HISTORY_LIMIT, Some((at, id)))
        );
        assert!(
            parse_query(&BulkLifecycleHistoryQuery {
                limit: None,
                cursor: Some("bad".into()),
            })
            .is_err()
        );
    }
}
