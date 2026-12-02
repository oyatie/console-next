// SPDX-License-Identifier: LicenseRef-Proprietary
//! Staging an edited live definition for a second person's approval.

use super::*;

pub(super) async fn edit_and_stage(
    service: &axum::Router,
    owner_pool: &PgPool,
    svc: &PasskeyService,
    token: &str,
    authenticator: &mut WebauthnAuthenticator<SoftPasskey>,
    cred_id: &str,
    id: &str,
) -> (i64, i64) {
    // Edit the live definition → stages a DRAFT revision, active keeps serving.
    let edited = send(
        service.clone(),
        "PATCH",
        &format!("/api/v1/workflow-studio/definitions/{id}"),
        token,
        Some(json!({ "display_name": "Four eyes (revised)" })),
    )
    .await;
    assert_eq!(edited.status, StatusCode::OK, "{:?}", edited.json);
    assert_eq!(
        edited.json["status"], "ACTIVE",
        "editing a live def must not take it out of service"
    );
    let active_before = edited.json["active_version"].as_i64().unwrap();

    // Publish → STAGE (does not apply).
    let body = step_up(owner_pool, svc, authenticator, cred_id).await;
    let staged = send(
        service.clone(),
        "POST",
        &format!("/api/v1/workflow-studio/definitions/{id}/publish"),
        token,
        Some(body.clone()),
    )
    .await;
    assert_eq!(staged.status, StatusCode::OK, "{:?}", staged.json);
    // A spent assertion is a refused step-up, not an expired token: no client renews and resends it.
    let replayed = send(
        service.clone(),
        "POST",
        &format!("/api/v1/workflow-studio/definitions/{id}/publish"),
        token,
        Some(body),
    )
    .await;
    assert_eq!(
        replayed.status,
        StatusCode::UNAUTHORIZED,
        "{:?}",
        replayed.json
    );
    assert_eq!(replayed.json["error"]["code"], "passkey_step_up_failed");
    assert_eq!(staged.json["status"], "ACTIVE");
    assert_eq!(
        staged.json["active_version"].as_i64().unwrap(),
        active_before,
        "staging must NOT change the active version"
    );
    let pending = staged.json["pending_version"].as_i64().unwrap();
    assert!(
        pending > active_before,
        "the staged pending revision is a newer version"
    );
    (active_before, pending)
}
