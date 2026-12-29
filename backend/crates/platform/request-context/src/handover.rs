// SPDX-License-Identifier: LicenseRef-Proprietary
//! The session of the last holder of the ops account after the last working day: naming the next holder, nothing else.
use console_kernel_core::KernelError;
use http::Method;

use crate::RequestContextError;

/// Every other call, also one added later, is refused.
pub const OWNER_HANDOVER_ROUTES: &[(Method, &str)] = &[
    (Method::POST, "/api/v1/auth/privacy-consent/status"),
    (Method::POST, "/api/v1/auth/privacy-consent/accept"),
    (Method::GET, "/api/v1/onboarding/terms"),
    (Method::POST, "/api/v1/auth/passkey/login/start"),
    (Method::GET, "/api/v1/access/ops"),
    (Method::POST, "/api/v1/access/ops/holders"),
];

/// Refuses the call unless it is on the list. No request line, no call.
pub(crate) fn admit(line: Option<(String, String)>) -> Result<(), RequestContextError> {
    let listed = line.is_some_and(|(method, path)| {
        OWNER_HANDOVER_ROUTES
            .iter()
            .any(|(allowed, open)| allowed.as_str() == method && *open == path)
    });
    if listed {
        return Ok(());
    }
    Err(RequestContextError::AccessScope(
        KernelError::forbidden("this login only names the next holder of the ops account")
            .with_code("owner_handover_only"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_listed_calls_pass() {
        let open = |method: &str, path: &str| admit(Some((method.into(), path.into()))).is_ok();
        for (method, path) in OWNER_HANDOVER_ROUTES {
            assert!(open(method.as_str(), path));
            assert!(!open("DELETE", path));
            assert!(!open(method.as_str(), &format!("{path}/")));
        }
        assert!(!open("GET", "/api/v1/users"));
        assert!(admit(None).is_err(), "a call without a request line");
    }
}
