// SPDX-License-Identifier: LicenseRef-Proprietary
//! A receipt opens a separate, tenant-scoped read. Never join customer messages here.
use super::*;
use console_kernel_core::{AuditAction, AuditEvent, TraceContext};
use console_platform_auth::AccessClaims;
use console_platform_db::insert_audit_event;
use serde_json::json;
use time::OffsetDateTime;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cursor {
    after: Option<String>,
}

/// `turn.since.position` of the last row read: the customer's turn (1 for each customer's
/// longest-waiting conversation, 2 for its next, ...), the waiting time in microseconds, and
/// the queue position that breaks ties.
fn parse(after: &str) -> Option<(i64, i64, i64)> {
    let mut parts = after.split('.').map(|part| part.parse::<i64>().ok());
    let cursor = (parts.next()??, parts.next()??, parts.next()??);
    (parts.next().is_none() && cursor.0 > 0 && cursor.1 >= 0 && cursor.2 > 0).then_some(cursor)
}

pub(super) async fn list(
    State(state): State<PlatformRestState>,
    Extension(p): Extension<PlatformPrincipal>,
    Extension(claims): Extension<AccessClaims>,
    Query(cursor): Query<Cursor>,
) -> Result<Json<Value>, PlatformError> {
    let after = match cursor.after.as_deref() {
        None => None,
        Some(value) => {
            Some(parse(value).ok_or_else(|| PlatformError::validation("invalid position"))?)
        }
    };
    let mut tx = crate::listing_authority::begin(
        &state,
        &p,
        &claims,
        "customer_replies",
        "platform principal cannot list customer requests",
    )
    .await?;
    let facts = load_operator_facts(&mut tx, p.user_id, None, None)
        .await
        .map_err(|_| PlatformError::forbidden("active operator required"))?;
    let platform = OrgId::platform();
    // Support authority is platform-wide today and never reads the customer, so one decision
    // covers every row; a per-customer grant would filter rows here, not refuse the page.
    support_store::require_support(Action::Cases, p.user_id, platform, platform, facts)?;
    support::arm(&mut tx, platform).await?;
    // Fair order: every customer's longest-waiting conversation, oldest first, before any
    // customer's second, so one customer's many requests cannot push the others back. A
    // conversation waiting longer than a day joins the first turn, so no wait grows unbounded.
    // shortcut: an answer between pages can move a later row of the same customer ahead of the
    // cursor until the next refresh; a stable per-customer turn needs a stored rank.
    let (turn, since, position) =
        after.map_or((None, None, None), |(a, b, c)| (Some(a), Some(b), Some(c)));
    let mut rows: Vec<(i64, i64, i64, Value)> = sqlx::query_as(
        "WITH queue AS (
           SELECT w.position, w.customer_id, w.request_id, w.waiting_since,
             CASE WHEN w.waiting_since <= now() - interval '24 hours' THEN 1
               ELSE row_number() OVER (PARTITION BY w.customer_id ORDER BY w.waiting_since, w.position) END AS turn,
             (extract(epoch FROM w.waiting_since) * 1000000)::bigint AS since
           FROM platform_request_waiting w
           JOIN platform_list_organizations() o ON o.id=w.customer_id
           WHERE w.org_id=$1 AND o.status IN ('ACTIVE','SUSPENDED'))
         SELECT turn, since, position,
           jsonb_build_object('org_id',customer_id,'request_id',request_id,'waiting_since',waiting_since)
         FROM queue WHERE $2::bigint IS NULL OR (turn, since, position) > ($2, $3::bigint, $4::bigint)
         ORDER BY turn, since, position LIMIT 26",
    )
    .bind(platform.as_uuid())
    .bind(turn)
    .bind(since)
    .bind(position)
    .fetch_all(tx.as_mut())
    .await
    .map_err(SupportError::from)?;
    let more = rows.len() > 25;
    rows.truncate(25);
    let after = rows
        .last()
        .filter(|_| more)
        .map(|(turn, since, position, _)| format!("{turn}.{since}.{position}"));
    let event = AuditEvent::new(
        Some(p.user_id),
        AuditAction::new("platform.request.waiting")
            .map_err(|_| SupportError::Refused("internal"))?,
        "platform_request",
        "waiting",
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_snapshots(None, Some(json!({"count":rows.len()})));
    insert_audit_event(&mut tx, &event)
        .await
        .map_err(SupportError::from)?;
    tx.commit().await.map_err(SupportError::from)?;
    let items: Vec<_> = rows.into_iter().map(|(_, _, _, row)| row).collect();
    Ok(Json(json!({"items":items,"after":after})))
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn a_cursor_is_three_whole_numbers_with_a_positive_turn_and_position() {
        assert_eq!(
            parse("2.1734567890123456.41"),
            Some((2, 1_734_567_890_123_456, 41))
        );
        for bad in [
            "", "1", "1.2", "0.1.1", "1.1.0", "1.-1.1", "1.2.3.4", "1.x.3", "-1.2.3",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
