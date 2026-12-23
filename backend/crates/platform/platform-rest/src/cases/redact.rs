// SPDX-License-Identifier: LicenseRef-Proprietary
//! Removing a conversation's text, for a requester who shared too much or a person's erasure
//! request: every message becomes the tombstone, while receipts, order and audit stay.
use super::*;
use crate::step_up::PlatformStepUpAssertion;
use serde_json::json;

/// Why staff remove a customer's text; recorded with the removal.
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(super) enum RedactionReason {
    ErasureRequest,
    SharedInError,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StaffRedaction {
    pub(super) step_up: Option<PlatformStepUpAssertion>,
    pub(super) reason_code: RedactionReason,
}

pub(super) async fn conversation(
    state: &PlatformRestState,
    viewer: Viewer,
    request: Uuid,
    reason: Option<RedactionReason>,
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
    // The events stay append-only for the runtime role; the function makes the one change and
    // reads its inputs from this transaction.
    let requester = viewer
        .requester()
        .map(|id| id.to_string())
        .unwrap_or_default();
    sqlx::query(
        "SELECT set_config('app.redact_request',$1,true), set_config('app.redact_requester',$2,true),
                set_config('app.redact_actor',$3,true)",
    )
    .bind(request.to_string())
    .bind(requester)
    .bind(viewer.actor.to_string())
    .execute(tx.as_mut())
    .await
    .map_err(SupportError::from)?;
    let removed: i32 = sqlx::query_scalar("SELECT platform_request_redact()")
        .fetch_one(tx.as_mut())
        .await
        .map_err(SupportError::from)?;
    // Repeating it changes nothing and records nothing.
    if removed > 0 {
        let snapshot = json!({ "messages": removed, "reason_code": reason });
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
