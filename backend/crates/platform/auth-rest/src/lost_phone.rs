// SPDX-License-Identifier: LicenseRef-Proprietary
//! `POST /api/v1/auth/lost-phone`: somebody without a sign-in says that a login's phone is gone.

use axum::Json;
use axum::extract::{Extension, State};
use axum::http::{HeaderMap, StatusCode};
use console_platform_auth::normalize_sign_in_id;
use console_platform_provisioning::report_lost_phone;
use console_platform_request_context::TrustedClientIp;
use serde::Deserialize;
use std::time::Duration;
use time::OffsetDateTime;

use crate::error::RestError;
use crate::rate_limit::{RateLimitEndpoint, rate_limit};
use crate::state::AuthRestState;

/// Longer than recording a report takes, so the time of the answer does not tell a known name from another.
const ANSWER_AFTER: Duration = Duration::from_millis(500);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LostPhoneRequest {
    identifier: String,
}

pub(crate) async fn lost_phone(
    State(state): State<AuthRestState>,
    headers: HeaderMap,
    trusted_client_ip: Option<Extension<TrustedClientIp>>,
    Json(body): Json<LostPhoneRequest>,
) -> Result<StatusCode, RestError> {
    let now = OffsetDateTime::now_utc();
    rate_limit(
        &state.pool,
        &headers,
        trusted_client_ip.map(|Extension(ip)| ip),
        RateLimitEndpoint::LostPhone,
        now,
    )
    .await?;
    let identifier =
        normalize_sign_in_id(&body.identifier).ok_or_else(RestError::sign_in_id_invalid)?;
    let (recorded, ()) = tokio::join!(
        report_lost_phone(&state.pool, &identifier, now),
        tokio::time::sleep(ANSWER_AFTER)
    );
    recorded.map_err(RestError::from_provisioning)?;
    Ok(StatusCode::NO_CONTENT)
}
