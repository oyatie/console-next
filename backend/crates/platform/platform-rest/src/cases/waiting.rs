// SPDX-License-Identifier: LicenseRef-Proprietary
//! A receipt opens a separate, tenant-scoped read. Never join customer messages here.
use super::*;
use console_kernel_core::{AuditAction, AuditEvent, TraceContext};
use console_platform_auth::AccessClaims;
use console_platform_authz::cedar_pbac::actions::support_session::Facts;
use console_platform_db::insert_audit_event;
use serde_json::json;
use time::OffsetDateTime;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cursor {
    after: Option<i64>,
    assignment: Option<AssignmentFilter>,
    min_wait_minutes: Option<u16>,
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
    if cursor.after.is_some_and(|v| v <= 0) {
        return Err(PlatformError::validation("invalid position"));
    }
    let (mut tx, facts) = begin(&state, &p, &claims).await?;
    let platform = OrgId::platform();
    let mut rows: Vec<(i64, Uuid, Value)> = sqlx::query_as(
        "SELECT w.position, w.customer_id,
           jsonb_build_object('org_id',w.customer_id,'request_id',w.request_id,'waiting_since',w.waiting_since,
             'position', w.position::text, 'assignment_version', COALESCE(a.revision,0),
             'assignment', ownership.state,
             'wait_minutes', GREATEST(0, floor(EXTRACT(EPOCH FROM statement_timestamp()-w.waiting_since)/60))::bigint)
         FROM platform_request_waiting w
         JOIN platform_list_organizations() o ON o.id=w.customer_id
         LEFT JOIN LATERAL (
            SELECT revision,actor_id,claimed FROM platform_request_assignments
            WHERE org_id=w.org_id AND position=w.position ORDER BY revision DESC LIMIT 1
         ) a ON true
         CROSS JOIN LATERAL (
            SELECT CASE WHEN a.claimed IS NOT TRUE THEN 'AVAILABLE'
                        WHEN a.actor_id=$3 THEN 'MINE' ELSE 'TAKEN' END AS state
         ) ownership
         WHERE w.org_id=$1 AND w.position>$2 AND o.status='ACTIVE'
           AND ($4::text IS NULL OR ownership.state=$4)
           AND ($5::integer IS NULL OR w.waiting_since <= statement_timestamp()-make_interval(mins => $5))
         ORDER BY w.position LIMIT 26",
    )
    .bind(platform.as_uuid())
    .bind(cursor.after.unwrap_or_default())
    .bind(p.user_id.as_uuid())
    .bind(cursor.assignment.as_ref().map(AssignmentFilter::as_str))
    .bind(cursor.min_wait_minutes.map(i32::from))
    .fetch_all(tx.as_mut())
    .await
    .map_err(SupportError::from)?;
    for (_, org, _) in &rows {
        support_store::require_support(
            Action::Cases,
            p.user_id,
            platform,
            OrgId::from_uuid(*org),
            facts,
        )?;
    }
    let more = rows.len() > 25;
    rows.truncate(25);
    let after = rows.last().filter(|_| more).map(|row| row.0.to_string());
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
    let items: Vec<_> = rows.into_iter().map(|(_, _, row)| row).collect();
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
    let written = sqlx::query(
        "INSERT INTO platform_request_assignments (org_id,position,revision,actor_id,claimed)
         SELECT w.org_id,w.position,$5,$6,$7
         FROM platform_request_waiting w
         JOIN platform_list_organizations() o ON o.id=w.customer_id
         LEFT JOIN LATERAL (
             SELECT revision,actor_id,claimed FROM platform_request_assignments
             WHERE org_id=w.org_id AND position=w.position ORDER BY revision DESC LIMIT 1
         ) a ON true
         WHERE w.org_id=$1 AND w.position=$2 AND w.customer_id=$3
           AND w.request_id=$4 AND o.status='ACTIVE'
           AND COALESCE(a.revision,0)=$5::integer-1
           AND (($7 AND a.claimed IS NOT TRUE) OR (NOT $7 AND a.claimed AND a.actor_id=$6))
         ON CONFLICT (position,revision) DO NOTHING",
    )
    .bind(platform.as_uuid())
    .bind(position)
    .bind(body.org_id)
    .bind(body.request_id)
    .bind(next)
    .bind(p.user_id.as_uuid())
    .bind(body.claim)
    .execute(tx.as_mut())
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
    if written.rows_affected() == 0 {
        // Re-read after a contested insert. Only the latest transition by
        // the same operator on this same active customer's receipt is a retry.
        let replay: Option<(i32, Uuid, bool)> = sqlx::query_as(
            "SELECT a.revision,a.actor_id,a.claimed
             FROM platform_request_waiting w
             JOIN platform_list_organizations() o ON o.id=w.customer_id
             JOIN platform_request_assignments a ON (a.org_id,a.position)=(w.org_id,w.position)
             WHERE w.org_id=$1 AND w.position=$2 AND w.customer_id=$3
               AND w.request_id=$4 AND o.status='ACTIVE'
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
    } else {
        let event = AuditEvent::new(
            Some(p.user_id),
            AuditAction::new("platform.request.assignment")
                .map_err(|_| SupportError::Refused("internal"))?,
            "platform_request",
            body.request_id.to_string(),
            TraceContext::generate(),
            OffsetDateTime::now_utc(),
        ).with_org(platform).with_snapshots(None, Some(json!({
            "customer_id":body.org_id, "position":body.position, "version":next, "claimed":body.claim,
        })));
        insert_audit_event(&mut tx, &event)
            .await
            .map_err(SupportError::from)?;
    }
    tx.commit().await.map_err(SupportError::from)?;
    Ok(Json(
        json!({"position":body.position,"assignment_version":next,"claimed":body.claim}),
    ))
}
