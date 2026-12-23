// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use axum::http::StatusCode;
use console_kernel_core::{ActorKind, AuditAction, AuditCommandContext, AuditEvent, TraceContext};
use console_platform_db::insert_audit_event;
use serde_json::json;
use time::OffsetDateTime;

const PAGE_SIZE: usize = 25;
/// New conversations one account may open in a rolling day, and messages of any kind it may
/// send. A replay of an accepted message counts once.
const OPENS_PER_DAY: i64 = 10;
const MESSAGES_PER_DAY: i64 = 200;

pub(super) async fn list(
    state: &PlatformRestState,
    viewer: Viewer,
    page: Page,
) -> Result<Json<Value>, PlatformError> {
    let mut tx = viewer.begin(state).await?;
    // Select only the latest revision per case unless the viewer requests a conversation.
    // Keep the cursor under the same account boundary as the actual messages.
    // Use the optional column only when present during a rolling expansion.
    // Each event shows the decision at that revision, never a future change.
    let mut rows: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',e.id,'request_id',e.request_id,'revision',e.revision,
          'category',e.category,'action',e.action,'vendor',e.vendor,'message',e.message,'created_at',e.created_at,
          'redacted',e.redacted_at IS NOT NULL)
          || CASE WHEN e.category='FEATURE' AND to_jsonb(e) ? 'disposition' THEN
             jsonb_build_object('disposition',to_jsonb(e)->>'disposition','last_disposition',(
               SELECT to_jsonb(d)->>'disposition' FROM platform_request_events d
               WHERE (d.org_id,d.request_id,d.requester_id)=(e.org_id,e.request_id,e.requester_id)
                 AND d.revision<=e.revision AND d.vendor AND d.category='FEATURE'
                 AND to_jsonb(d)->>'disposition' IS NOT NULL
               ORDER BY d.revision DESC LIMIT 1))
             ELSE '{}'::jsonb END
         FROM platform_request_events e
         WHERE e.org_id=$1 AND ($2::uuid IS NULL OR e.requester_id=$2)
           AND CASE WHEN $3::uuid IS NOT NULL THEN e.request_id=$3 ELSE NOT EXISTS (
             SELECT 1 FROM platform_request_events n WHERE n.org_id=e.org_id
               AND n.request_id=e.request_id AND n.revision>e.revision) END
           AND ($4::uuid IS NULL OR (e.created_at,e.id)<(
             SELECT c.created_at,c.id FROM platform_request_events c WHERE c.org_id=$1 AND c.id=$4
               AND ($2 IS NULL OR c.requester_id=$2) AND ($3 IS NULL OR c.request_id=$3)))
         ORDER BY e.created_at DESC,e.id DESC LIMIT 26")
        .bind(viewer.org.as_uuid()).bind(viewer.requester()).bind(page.request_id).bind(page.before)
        .fetch_all(tx.as_mut()).await.map_err(SupportError::from)?;
    let more = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    // Staff reading a customer's messages is a cross-tenant read: record who read which
    // conversation, in the customer's trail, without any message text.
    if viewer.vendor {
        let target = page
            .request_id
            .map_or_else(|| "list".to_owned(), |id| id.to_string());
        let snapshot =
            json!({"request_id":page.request_id,"before":page.before,"count":rows.len()});
        audit(&mut tx, &viewer, "platform.request.read", target, snapshot).await?;
    }
    tx.commit().await.map_err(SupportError::from)?;
    let before = rows.last().filter(|_| more).map(|r| &r["id"]);
    Ok(Json(json!({"items":rows,"before":before})))
}

fn conflict() -> PlatformError {
    PlatformError::new(
        StatusCode::CONFLICT,
        "conflict",
        "reload the current request before sending",
    )
}

pub(super) async fn audit(
    tx: &mut Transaction<'_, Postgres>,
    viewer: &Viewer,
    action: &str,
    target: String,
    snapshot: Value,
) -> Result<(), SupportError> {
    let mut context = AuditCommandContext::for_actor(Some(viewer.actor));
    context.org_id = Some(viewer.org);
    context.actor_kind = ActorKind::TenantUser;
    if viewer.vendor {
        context.actor_kind = ActorKind::SupportOperator;
        // Staff have no account in the customer, whose audit would otherwise show a bare id.
        let name = support_store::label(tx, OrgId::platform(), *viewer.actor.as_uuid(), true);
        context.actor_display = Some(name.await?);
        support::arm(tx, viewer.org).await?;
    }
    let event = AuditEvent::new(
        Some(viewer.actor),
        AuditAction::new(action).map_err(|_| SupportError::Refused("internal"))?,
        "platform_request",
        target,
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_org(viewer.org)
    .with_command_context(context)
    .with_snapshots(None, Some(snapshot));
    insert_audit_event(tx, &event).await?;
    Ok(())
}

pub(super) async fn write(
    state: &PlatformRestState,
    viewer: Viewer,
    body: Message,
) -> Result<Json<Value>, PlatformError> {
    if body.disposition.is_some()
        && !(viewer.vendor
            && matches!(body.category, PlatformRequestCategory::Feature)
            && matches!(
                body.action,
                PlatformRequestAction::Reply | PlatformRequestAction::Resolve
            ))
    {
        return Err(PlatformError::validation(
            "only a vendor feature response can set a decision",
        ));
    }
    let text = body.message.trim();
    if body.id.is_nil()
        || body.request_id.is_nil()
        || body.expected_revision < 0
        || text.is_empty()
        || body.message.chars().count() > 2000
        || text.contains('\0')
    {
        return Err(PlatformError::validation("invalid request or message"));
    }
    let revision = body.expected_revision.checked_add(1).ok_or_else(conflict)?;
    let mut tx = viewer.begin(state).await?;
    let org = viewer.org.as_uuid();
    let actor = viewer.actor.as_uuid();
    if !viewer.vendor {
        // Concurrent writes may pass the count together; the caps bound a flood, not an exact number.
        let (opened, sent): (i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE action='OPEN'), count(*) FROM platform_request_events
             WHERE org_id=$1 AND requester_id=$2 AND NOT vendor AND id<>$3
               AND created_at > clock_timestamp() - interval '24 hours'",
        )
        .bind(org)
        .bind(actor)
        .bind(body.id)
        .fetch_one(tx.as_mut())
        .await
        .map_err(SupportError::from)?;
        if sent >= MESSAGES_PER_DAY
            || (body.action == PlatformRequestAction::Open && opened >= OPENS_PER_DAY)
        {
            return Err(PlatformError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_requests",
                "too many requests from this account today; retry tomorrow",
            ));
        }
    }
    // Inspect the exact predecessor. The unique revision constraint serializes
    // concurrent replies, including a retry after a successful commit.
    let requester = if body.action == PlatformRequestAction::Open {
        if viewer.vendor || body.request_id != body.id || revision != 1 {
            return Err(PlatformError::forbidden("only a requester can open a case"));
        }
        *actor
    } else {
        let (owner, prior): (Uuid, String) = sqlx::query_as(
            "SELECT requester_id,action FROM platform_request_events
             WHERE org_id=$1 AND request_id=$2 AND revision=$3 AND category=$4
               AND ($5::uuid IS NULL OR requester_id=$5)",
        )
        .bind(org)
        .bind(body.request_id)
        .bind(body.expected_revision)
        .bind(body.category.as_str())
        .bind(viewer.requester())
        .fetch_optional(tx.as_mut())
        .await
        .map_err(SupportError::from)?
        .ok_or(SupportError::Refused("not_found"))?;
        let permitted = match body.action {
            PlatformRequestAction::Reply => prior != "RESOLVE",
            // A resolved feature request still moves from planned to delivered.
            PlatformRequestAction::Resolve => prior != "RESOLVE" || body.disposition.is_some(),
            PlatformRequestAction::Reopen => prior == "RESOLVE" && !viewer.vendor,
            PlatformRequestAction::Open => false,
        };
        if !permitted || body.id == body.request_id {
            return Err(conflict());
        }
        owner
    };
    // Keep the ordinary insert usable on either side of the additive migration.
    let insert = sqlx::query(if body.disposition.is_some() {
        "INSERT INTO platform_request_events
         (org_id,id,request_id,revision,requester_id,actor_id,vendor,category,action,message,disposition)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) ON CONFLICT DO NOTHING"
    } else {
        "INSERT INTO platform_request_events
         (org_id,id,request_id,revision,requester_id,actor_id,vendor,category,action,message)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT DO NOTHING"
    })
    .bind(org)
    .bind(body.id)
    .bind(body.request_id)
    .bind(revision)
    .bind(requester)
    .bind(actor)
    .bind(viewer.vendor)
    .bind(body.category.as_str())
    .bind(body.action.as_str())
    .bind(text);
    let inserted = match body.disposition {
        Some(decision) => insert.bind(decision.as_str()),
        None => insert,
    }
    .execute(tx.as_mut())
    .await
    .map_err(SupportError::from)?
    .rows_affected();
    if inserted == 1 {
        sqlx::query("SELECT platform_request_waiting_sync($1,$2)")
            .bind(org)
            .bind(body.id)
            .execute(tx.as_mut())
            .await
            .map_err(SupportError::from)?;
        let snapshot = json!({"id":body.id,"revision":revision,"action":body.action,"category":body.category,
                   "disposition":body.disposition});
        let target = body.request_id.to_string();
        audit(&mut tx, &viewer, "platform.request.event", target, snapshot).await?;
        if viewer.vendor {
            // The case owner comes from the authorized predecessor. Keep private content,
            // receipt IDs and support staff identities out of the notification stream. The link is
            // this source's own, so muting it never reaches the account security notices.
            sqlx::query(
                "INSERT INTO notifications
                   (org_id,recipient_user_id,category,body,link,dedup_key)
                 SELECT org_id,id,'platform.request.update',
                   'platform_request.updated.v1',
                   jsonb_build_object('type','screen','screen','platform-requests'),
                   'platform.request.update:' || $3::uuid::text
                 FROM users WHERE org_id=$1 AND id=$2 AND is_active",
            )
            .bind(org)
            .bind(requester)
            .bind(body.id)
            .execute(tx.as_mut())
            .await
            .map_err(SupportError::from)?;
        }
    } else {
        let same: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM platform_request_events e WHERE org_id=$1 AND id=$2
             AND actor_id=$3 AND request_id=$4 AND revision=$5 AND category=$6 AND action=$7 AND message=$8 AND vendor=$9
             AND (to_jsonb(e)->>'disposition') IS NOT DISTINCT FROM $10::text)")
            .bind(org).bind(body.id).bind(actor).bind(body.request_id).bind(revision).bind(body.category.as_str())
            .bind(body.action.as_str()).bind(text).bind(viewer.vendor)
            .bind(body.disposition.map(FeatureDisposition::as_str))
            .fetch_one(tx.as_mut()).await.map_err(SupportError::from)?;
        if !same {
            return Err(conflict());
        }
    }
    tx.commit().await.map_err(SupportError::from)?;
    Ok(Json(
        json!({"request_id":body.request_id,"id":body.id,"revision":revision}),
    ))
}
