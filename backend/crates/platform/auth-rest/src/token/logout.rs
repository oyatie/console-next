use crate::context::request::authenticated_user_context;
use crate::cookies::refresh_clear_cookie;
use crate::cookies::select_refresh_credential;
use crate::cookies::wants_cookie_transport;
use crate::cookies::with_refresh_cookie;
use crate::dto::token::LogoutRequest;
use crate::error::RestError;
use crate::state::AuthRestState;
use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use console_platform_db::DbError;
use console_platform_db::with_audits;
use time::OffsetDateTime;

pub(crate) async fn logout(
    State(state): State<AuthRestState>,
    headers: HeaderMap,
    Json(body): Json<LogoutRequest>,
) -> Result<Response, RestError> {
    let services = state.services()?;
    let cookie_mode = wants_cookie_transport(&headers);
    // Read the token from the cookie (web) or the body (mobile). A logout with no
    // token is a no-op success: the session is already gone client-side, and we
    // still clear the cookie for the web client below.
    let refresh = select_refresh_credential(
        &headers,
        body.refresh_token,
        &services.rp_origin.origin().ascii_serialization(),
    )?;
    if let Some(refresh) = refresh.as_deref() {
        services
            .refresh_tokens
            .revoke_family_for_logout(&state.pool, refresh, OffsetDateTime::now_utc())
            .await
            .map_err(RestError::from_refresh)?;
    }
    // Always clear the cookie for the web transport so a stale token cannot linger
    // in the browser after the family is revoked.
    if cookie_mode {
        let response = StatusCode::NO_CONTENT.into_response();
        Ok(with_refresh_cookie(response, refresh_clear_cookie()))
    } else {
        Ok(StatusCode::NO_CONTENT.into_response())
    }
}

/// `POST /api/v1/auth/logout-everywhere`: ends every session of the caller, this one too, and keeps the passkeys.
/// Ending access asks for no passkey: the phone that holds it may be the lost one.
pub(crate) async fn logout_everywhere(
    State(state): State<AuthRestState>,
    headers: HeaderMap,
) -> Result<Response, RestError> {
    let services = state.services()?;
    let (user_id, org_id) = authenticated_user_context(&state.pool, services, &headers).await?;
    with_audits::<_, (), RestError>(&state.pool, org_id, move |tx| {
        Box::pin(async move {
            if console_platform_auth::lock_account_tx(tx, org_id, user_id)
                .await
                .map_err(DbError::Sqlx)?
                != Some(true)
            {
                return Err(RestError::unauthorized("inactive or missing Account"));
            }
            let ended = console_platform_auth::end_own_sessions_tx(
                tx,
                org_id,
                user_id,
                None,
                OffsetDateTime::now_utc(),
            )
            .await
            .map_err(|err| RestError::internal(err.to_string()))?;
            Ok(((), vec![ended]))
        })
    })
    .await?;
    let response = StatusCode::NO_CONTENT.into_response();
    Ok(if wants_cookie_transport(&headers) {
        with_refresh_cookie(response, refresh_clear_cookie())
    } else {
        response
    })
}
