// SPDX-License-Identifier: LicenseRef-Proprietary
//! The session of somebody who has left: their own pay slips and certificates, nothing else.
use console_kernel_core::KernelError;
use console_platform_auth::{AccessClaims, JwtVerifier};
use http::{HeaderMap, Method};
use sqlx::PgPool;

use crate::RequestContextError;

pub const FORMER_LOGIN_LIMITED_MESSAGE: &str =
    "this login opens only the account's own pay slips and certificates";

/// Reading and accepting the notice, renewing and ending the session: they come before the consent.
const BEFORE_CONSENT: &[(Method, &str)] = &[
    (Method::POST, "/api/v1/auth/privacy-consent/status"),
    (Method::POST, "/api/v1/auth/privacy-consent/accept"),
    (Method::GET, "/api/v1/onboarding/terms"),
    (Method::POST, "/api/v1/auth/passkey/login/start"),
    (Method::POST, "/api/v1/auth/passkey/login/finish"),
    (Method::POST, "/api/v1/auth/token/refresh"),
    (Method::POST, "/api/v1/auth/logout"),
];

/// Every other call, also one added later, is refused. A new entry needs a reason why somebody who has left may have it.
const OWN_PAPERS: &[(Method, &str)] = &[
    (Method::GET, "/api/v1/me/inbox-docs"),
    (Method::GET, "/api/v1/me/inbox-docs/{id}"),
    (Method::GET, "/api/v1/me/certificates"),
    (Method::POST, "/api/v1/me/certificates"),
    (Method::GET, "/api/v1/me/certificates/{id}"),
];

/// The complete list, method and path template.
pub fn former_login_routes() -> impl Iterator<Item = &'static (Method, &'static str)> {
    BEFORE_CONSENT.iter().chain(OWN_PAPERS)
}

/// `{id}` stands for a UUID only, so a fixed path added beside it stays closed.
fn listed(list: &[(Method, &str)], method: &str, path: &str) -> bool {
    list.iter().any(|(allowed, template)| {
        allowed.as_str() == method
            && match template.strip_suffix("{id}") {
                Some(prefix) => path
                    .strip_prefix(prefix)
                    .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok()),
                None => *template == path,
            }
    })
}

/// Refuses the call unless it is on the list. No request line, no call.
pub(crate) fn admit(line: Option<(String, String)>) -> Result<(), RequestContextError> {
    match line {
        Some((method, path))
            if listed(BEFORE_CONSENT, &method, &path) || listed(OWN_PAPERS, &method, &path) =>
        {
            Ok(())
        }
        _ => Err(limited()),
    }
}

fn limited() -> RequestContextError {
    RequestContextError::AccessScope(
        KernelError::forbidden(FORMER_LOGIN_LIMITED_MESSAGE).with_code("former_login_limited"),
    )
}

/// The door of the whole application: after the consent and before any handler, so a route that forgets to ask is
/// closed too. The request boundary asks the same list again with the account in hand.
pub async fn former_login_refusal(
    pool: &PgPool,
    verifier: &JwtVerifier,
    claims: &AccessClaims,
    headers: &HeaderMap,
    (method, path): (&str, &str),
) -> Option<axum::response::Response> {
    claims.former_until?;
    if listed(BEFORE_CONSENT, method, path) {
        return None;
    }
    let refusal = match crate::privacy::ensure_consent(pool, verifier, headers).await {
        Ok(()) => admit(Some((method.to_owned(), path.to_owned()))).err(),
        Err(error) => Some(error),
    };
    refusal.map(|error| crate::error_response::error_response_for(&error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_listed_method_and_a_record_id_pass() {
        let id = "0198c0de-0000-7000-8000-000000000001";
        let open = |method: &str, path: &str| admit(Some((method.into(), path.into()))).is_ok();
        assert!(open("GET", "/api/v1/me/certificates"));
        assert!(open("GET", &format!("/api/v1/me/certificates/{id}")));
        for (method, path) in [
            ("DELETE", "/api/v1/me/certificates".to_owned()),
            ("GET", "/api/v1/me/certificates/".to_owned()),
            ("GET", "/api/v1/me/certificates/settings".to_owned()),
            ("GET", format!("/api/v1/me/certificates/{id}/file")),
            ("GET", format!("/api/v1/me/inbox-docs/{id}/../../profile")),
            (
                "POST",
                format!("/api/v1/me/inbox-docs/{id}/confirm-receipt"),
            ),
            ("GET", "/api/v1/users/me".to_owned()),
        ] {
            assert!(!open(method, &path), "{method} {path}");
        }
        assert!(admit(None).is_err(), "a call without a request line");
    }
}
