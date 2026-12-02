// SPDX-License-Identifier: LicenseRef-Proprietary
//! The fresh passkey step-up an object action requires.

use axum::http::StatusCode;
use console_platform_authz::Principal;

use super::{ObjectActionStepUpAssertionRequest, RegistryRestState, RestError};

pub(super) async fn verify_object_action_step_up(
    state: &RegistryRestState,
    principal: &Principal,
    step_up: Option<ObjectActionStepUpAssertionRequest>,
) -> Result<(), RestError> {
    let step_up = step_up.ok_or_else(|| {
        RestError::new(
            StatusCode::PRECONDITION_REQUIRED,
            "passkey_step_up_required",
            "object action execution requires a fresh passkey step-up",
        )
    })?;
    let verifier = state.passkey_step_up.as_ref().ok_or_else(|| {
        RestError::unavailable("passkey step-up is not configured for registry API")
    })?;
    verifier
        .verify_step_up_for_user(
            state.store.pool(),
            step_up.ceremony_id,
            step_up.credential,
            *principal.user_id.as_uuid(),
        )
        .await
        // Not `unauthorized`: a client renews an expired token on that code and sends the command again.
        .map_err(|_| {
            RestError::new(
                StatusCode::UNAUTHORIZED,
                "passkey_step_up_failed",
                "passkey step-up failed",
            )
        })?;
    Ok(())
}
