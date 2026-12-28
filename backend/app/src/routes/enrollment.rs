//! The route gate of the two restricted sessions: the first sign-in with a code, and somebody who has left.

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::middleware::Next;
use axum::response::IntoResponse;
use axum::{Json, Router};
use console_platform_auth::{AccessClaims, JwtVerifier};
use console_platform_request_context::former::former_login_refusal;
use sqlx::PgPool;

fn session_claims(verifier: &JwtVerifier, headers: &HeaderMap) -> Option<AccessClaims> {
    let token = headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")?;
    verifier.verify_access_token(token.trim()).ok()
}

/// Somebody who has left reaches only the routes listed for them, whatever a handler checks itself.
pub(crate) fn with_former_login_gate(
    router: Router,
    pool: Option<PgPool>,
    verifier: Option<JwtVerifier>,
) -> Router {
    let (Some(pool), Some(verifier)) = (pool, verifier) else {
        return router;
    };
    router.layer(axum::middleware::from_fn(
        move |request: Request<Body>, next: Next| {
            let (pool, verifier) = (pool.clone(), verifier.clone());
            async move {
                let (parts, body) = request.into_parts();
                if let Some(claims) = session_claims(&verifier, &parts.headers) {
                    let line = (parts.method.as_str(), parts.uri.path());
                    if let Some(refusal) =
                        former_login_refusal(&pool, &verifier, &claims, &parts.headers, line).await
                    {
                        return refusal;
                    }
                }
                next.run(Request::from_parts(parts, body)).await
            }
        },
    ))
}

/// An OTP enrollment session (verified `enrollment` claim) reaches only
/// [`console_platform_auth_rest::ENROLLMENT_ROUTE_PATHS`]; every other route —
/// tenant, platform, or auth — answers 403 `passkey_required` before any
/// handler runs. Request validation binds the claim to the family's stored OTP
/// source, and the principal resolvers refuse it too (realtime included), so
/// this layer is the uniform error shape, not the only barrier.
pub(crate) fn with_enrollment_gate(router: Router, verifier: Option<JwtVerifier>) -> Router {
    router.layer(axum::middleware::from_fn(
        move |request: Request<Body>, next: Next| {
            let verifier = verifier.clone();
            async move {
                let enrollment = verifier
                    .as_ref()
                    .and_then(|verifier| session_claims(verifier, request.headers()))
                    .is_some_and(|claims| claims.enrollment);
                let document_read = request.method() == axum::http::Method::GET
                    && request.uri().path() == console_onboarding_rest::TERMS_PATH;
                if enrollment
                    && !document_read
                    && !console_platform_auth_rest::ENROLLMENT_ROUTE_PATHS
                        .contains(&request.uri().path())
                {
                    return (
                        StatusCode::FORBIDDEN,
                        Json(serde_json::json!({ "error": {
                            "code": "passkey_required",
                            "message": console_platform_request_context::PASSKEY_REQUIRED_MESSAGE,
                        }})),
                    )
                        .into_response();
                }
                next.run(request).await
            }
        },
    ))
}
