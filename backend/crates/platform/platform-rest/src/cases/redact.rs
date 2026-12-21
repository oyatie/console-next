// SPDX-License-Identifier: LicenseRef-Proprietary
//! Removing a conversation's text, for a requester who shared too much or a person's erasure
//! request: every message becomes the tombstone, while receipts, order and audit stay.
use super::*;
use serde_json::json;

const TOMBSTONE: &str = "[redacted]";

pub(super) async fn conversation(
    state: &PlatformRestState,
    viewer: Viewer,
    request: Uuid,
) -> Result<Json<Value>, PlatformError> {
    let mut tx = viewer.begin(state).await?;
    let org = viewer.org.as_uuid();
    // A requester reaches only their own conversations; staff reach the customer's.
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM platform_request_events
         WHERE org_id=$1 AND request_id=$2 AND ($3::uuid IS NULL OR requester_id=$3))",
    )
    .bind(org)
    .bind(request)
    .bind(viewer.requester())
    .fetch_one(tx.as_mut())
    .await
    .map_err(SupportError::from)?;
    if !known {
        return Err(SupportError::Refused("not_found").into());
    }
    let removed = sqlx::query(
        "UPDATE platform_request_events SET message=$3, redacted_at=clock_timestamp(), redacted_by=$4
         WHERE org_id=$1 AND request_id=$2 AND redacted_at IS NULL",
    )
    .bind(org)
    .bind(request)
    .bind(TOMBSTONE)
    .bind(viewer.actor.as_uuid())
    .execute(tx.as_mut())
    .await
    .map_err(SupportError::from)?
    .rows_affected();
    // Repeating it changes nothing and records nothing.
    if removed > 0 {
        let snapshot = json!({ "messages": removed });
        let target = request.to_string();
        ledger::audit(
            &mut tx,
            &viewer,
            "platform.request.redact",
            target,
            snapshot,
        )
        .await?;
    }
    tx.commit().await.map_err(SupportError::from)?;
    Ok(Json(json!({ "request_id": request, "redacted": removed })))
}
