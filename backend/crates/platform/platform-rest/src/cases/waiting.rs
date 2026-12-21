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
    after: Option<i64>,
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
    support_store::require_support(Action::Cases, p.user_id, platform, platform, facts)?;
    support::arm(&mut tx, platform).await?;
    let mut rows: Vec<(i64, Uuid, Value)> = sqlx::query_as(
        "SELECT w.position, w.customer_id,
           jsonb_build_object('org_id',w.customer_id,'request_id',w.request_id,'waiting_since',w.waiting_since)
         FROM platform_request_waiting w
         JOIN platform_list_organizations() o ON o.id=w.customer_id
         WHERE w.org_id=$1 AND w.position>$2 AND o.status='ACTIVE'
         ORDER BY w.position LIMIT 26",
    )
    .bind(platform.as_uuid())
    .bind(cursor.after.unwrap_or_default())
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
