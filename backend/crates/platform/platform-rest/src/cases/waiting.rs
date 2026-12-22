// SPDX-License-Identifier: LicenseRef-Proprietary
//! A receipt opens a separate, tenant-scoped read. Never join customer messages here.
use super::*;
use console_kernel_core::{AuditAction, AuditEvent, TraceContext};
use console_platform_auth::AccessClaims;
use console_platform_authz::Role;
use console_platform_authz::cedar_pbac::actions::support_session::Facts;
use console_platform_db::insert_audit_event;
use serde_json::json;
use time::OffsetDateTime;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cursor {
    after: Option<String>,
    assignment: Option<AssignmentFilter>,
    min_wait_minutes: Option<u16>,
}

/// `turn.since.position` of the last row read: the customer's turn (1 for each customer's
/// longest-waiting conversation, 2 for its next, ...), the waiting time in microseconds, and
/// the queue position that breaks ties.
fn parse(after: &str) -> Option<(i64, i64, i64)> {
    let mut parts = after.split('.').map(|part| part.parse::<i64>().ok());
    let cursor = (parts.next()??, parts.next()??, parts.next()??);
    (parts.next().is_none() && cursor.0 > 0 && cursor.1 >= 0 && cursor.2 > 0).then_some(cursor)
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum AssignmentFilter {
    Available,
    Mine,
    Taken,
}

impl AssignmentFilter {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Available => "AVAILABLE",
            Self::Mine => "MINE",
            Self::Taken => "TAKEN",
        }
    }
}

async fn begin(
    state: &PlatformRestState,
    p: &PlatformPrincipal,
    claims: &AccessClaims,
) -> Result<(Transaction<'static, Postgres>, Facts), PlatformError> {
    let mut tx = crate::listing_authority::begin(
        state,
        p,
        claims,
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
    Ok((tx, facts))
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
    let (mut tx, _) = begin(&state, &p, &claims).await?;
    let platform = OrgId::platform();
    // Fair order: every customer's longest-waiting conversation, oldest first, before any
    // customer's second, so one customer's many requests cannot push the others back. A
    // conversation waiting longer than a day joins the first turn, so no wait grows unbounded.
    // The filters apply first, so the turns count only the conversations they keep.
    // A claim counts while its operator is still one; after that the reply is available again.
    // shortcut: an answer between pages, or a claim or release under the assignment filter, renumbers
    // that customer's turns, so its next row can fall behind the cursor and stay off later pages
    // until the list is refreshed; a stable per-customer turn needs a stored rank.
    let (turn, since, position) =
        after.map_or((None, None, None), |(a, b, c)| (Some(a), Some(b), Some(c)));
    let mut rows: Vec<(i64, i64, i64, Value)> = sqlx::query_as(
        "WITH queue AS (
           SELECT w.position, w.customer_id, w.request_id, w.waiting_since,
             CASE WHEN w.waiting_since <= now() - interval '24 hours' THEN 1
               ELSE row_number() OVER (PARTITION BY w.customer_id ORDER BY w.waiting_since, w.position) END AS turn,
             (extract(epoch FROM w.waiting_since) * 1000000)::bigint AS since,
             COALESCE(a.revision,0) AS assignment_version, ownership.state AS assignment
           FROM platform_request_waiting w
           JOIN platform_list_organizations() o ON o.id=w.customer_id
           LEFT JOIN LATERAL (
             SELECT s.revision,s.actor_id,s.claimed AND EXISTS (
               SELECT 1 FROM users u WHERE u.org_id=s.org_id AND u.id=s.actor_id
                 AND u.is_active AND $8=ANY(u.roles)) AS held
             FROM platform_request_assignments s
             WHERE s.org_id=w.org_id AND s.position=w.position ORDER BY s.revision DESC LIMIT 1) a ON true
           CROSS JOIN LATERAL (
             SELECT CASE WHEN a.held IS NOT TRUE THEN 'AVAILABLE'
                         WHEN a.actor_id=$5 THEN 'MINE' ELSE 'TAKEN' END AS state) ownership
           WHERE w.org_id=$1 AND o.status IN ('ACTIVE','SUSPENDED')
             AND ($6::text IS NULL OR ownership.state=$6)
             AND ($7::integer IS NULL OR w.waiting_since <= statement_timestamp()-make_interval(mins => $7)))
         SELECT turn, since, position,
           jsonb_build_object('org_id',customer_id,'request_id',request_id,'waiting_since',waiting_since,
             'position',position::text,'assignment_version',assignment_version,'assignment',assignment,
             'wait_minutes',GREATEST(0, floor(EXTRACT(EPOCH FROM statement_timestamp()-waiting_since)/60))::bigint)
         FROM queue WHERE $2::bigint IS NULL OR (turn, since, position) > ($2, $3::bigint, $4::bigint)
         ORDER BY turn, since, position LIMIT 26",
    )
    .bind(platform.as_uuid())
    .bind(turn)
    .bind(since)
    .bind(position)
    .bind(p.user_id.as_uuid())
    .bind(cursor.assignment.as_ref().map(AssignmentFilter::as_str))
    .bind(cursor.min_wait_minutes.map(i32::from))
    .bind(Role::SuperAdmin.as_str())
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReplyAssignment {
    org_id: Uuid,
    request_id: Uuid,
    position: String,
    expected_version: i32,
    claim: bool,
}

fn conflict() -> PlatformError {
    PlatformError::new(
        axum::http::StatusCode::CONFLICT,
        "conflict",
        "refresh the waiting list before changing this assignment",
    )
}

// This coordinates work only. It grants no authority and never blocks an
// authorized colleague from responding when the person handling a case is away.
pub(super) async fn assign(
    State(state): State<PlatformRestState>,
    Extension(p): Extension<PlatformPrincipal>,
    Extension(claims): Extension<AccessClaims>,
    Json(body): Json<ReplyAssignment>,
) -> Result<Json<Value>, PlatformError> {
    let position = body
        .position
        .parse::<i64>()
        .ok()
        .filter(|v| *v > 0 && v.to_string() == body.position)
        .ok_or_else(|| PlatformError::validation("invalid waiting position"))?;
    let platform = OrgId::platform();
    if body.org_id.is_nil()
        || body.org_id == *platform.as_uuid()
        || body.request_id.is_nil()
        || body.expected_version < 0
    {
        return Err(PlatformError::validation("invalid assignment"));
    }
    let next = body.expected_version.checked_add(1).ok_or_else(conflict)?;
    let (mut tx, facts) = begin(&state, &p, &claims).await?;
    support_store::require_support(
        Action::Cases,
        p.user_id,
        platform,
        OrgId::from_uuid(body.org_id),
        facts,
    )?;
    // The unique position/revision pair serializes competitors. A reply
    // concurrently deleting the waiting row wins through the parent FK.
    let written: Option<Option<Uuid>> = sqlx::query_scalar(
        "WITH latest AS (
           SELECT w.org_id,w.position,
             CASE WHEN a.claimed AND a.actor_id<>$6 THEN a.actor_id END AS departed
           FROM platform_request_waiting w
           JOIN platform_list_organizations() o ON o.id=w.customer_id
           LEFT JOIN LATERAL (
             SELECT s.revision,s.actor_id,s.claimed,s.claimed AND EXISTS (
               SELECT 1 FROM users u WHERE u.org_id=s.org_id AND u.id=s.actor_id
                 AND u.is_active AND $8=ANY(u.roles)) AS held
             FROM platform_request_assignments s
             WHERE s.org_id=w.org_id AND s.position=w.position ORDER BY s.revision DESC LIMIT 1
           ) a ON true
           WHERE w.org_id=$1 AND w.position=$2 AND w.customer_id=$3
             AND w.request_id=$4 AND o.status IN ('ACTIVE','SUSPENDED')
             AND COALESCE(a.revision,0)=$5::integer-1
             AND (($7 AND a.held IS NOT TRUE) OR (NOT $7 AND a.held AND a.actor_id=$6))),
         written AS (
           INSERT INTO platform_request_assignments (org_id,position,revision,actor_id,claimed)
           SELECT org_id,position,$5,$6,$7 FROM latest
           ON CONFLICT (position,revision) DO NOTHING RETURNING position)
         SELECT departed FROM latest JOIN written USING (position)",
    )
    .bind(platform.as_uuid())
    .bind(position)
    .bind(body.org_id)
    .bind(body.request_id)
    .bind(next)
    .bind(p.user_id.as_uuid())
    .bind(body.claim)
    .bind(Role::SuperAdmin.as_str())
    .fetch_optional(tx.as_mut())
    .await
    .map_err(|err| {
        if err
            .as_database_error()
            .is_some_and(|e| e.is_foreign_key_violation())
        {
            conflict()
        } else {
            PlatformError::from(SupportError::from(err))
        }
    })?;
    if let Some(departed) = written {
        // A takeover names the operator whose claim no longer counts.
        let before = departed.map(|id| json!({"claimed":true,"operator_id":id}));
        let event = AuditEvent::new(
            Some(p.user_id),
            AuditAction::new("platform.request.assignment")
                .map_err(|_| SupportError::Refused("internal"))?,
            "platform_request",
            body.request_id.to_string(),
            TraceContext::generate(),
            OffsetDateTime::now_utc(),
        ).with_org(platform).with_snapshots(before, Some(json!({
            "customer_id":body.org_id, "position":body.position, "version":next, "claimed":body.claim,
        })));
        insert_audit_event(&mut tx, &event)
            .await
            .map_err(SupportError::from)?;
    } else {
        // Re-read after a contested insert. Only the latest transition by
        // the same operator on this same served customer's receipt is a retry.
        let replay: Option<(i32, Uuid, bool)> = sqlx::query_as(
            "SELECT a.revision,a.actor_id,a.claimed
             FROM platform_request_waiting w
             JOIN platform_list_organizations() o ON o.id=w.customer_id
             JOIN platform_request_assignments a ON (a.org_id,a.position)=(w.org_id,w.position)
             WHERE w.org_id=$1 AND w.position=$2 AND w.customer_id=$3
               AND w.request_id=$4 AND o.status IN ('ACTIVE','SUSPENDED')
             ORDER BY a.revision DESC LIMIT 1",
        )
        .bind(platform.as_uuid())
        .bind(position)
        .bind(body.org_id)
        .bind(body.request_id)
        .fetch_optional(tx.as_mut())
        .await
        .map_err(SupportError::from)?;
        if replay != Some((next, *p.user_id.as_uuid(), body.claim)) {
            return Err(conflict());
        }
    }
    tx.commit().await.map_err(SupportError::from)?;
    Ok(Json(
        json!({"position":body.position,"assignment_version":next,"claimed":body.claim}),
    ))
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
