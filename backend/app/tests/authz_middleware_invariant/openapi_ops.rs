// SPDX-License-Identifier: LicenseRef-Proprietary
use http::Method;

const OPENAPI_YAML: &str = include_str!("../../../openapi/openapi.yaml");

#[derive(Debug, Clone)]
pub(super) struct OpenApiOp {
    pub(super) method: Method,
    pub(super) path: String,
    pub(super) requires_bearer_auth: bool,
}

/// Explicit allow-list of intentionally public (unauthenticated) operations,
/// keyed by `(Method, path)`. None of these may declare `bearerAuth` in OpenAPI.
/// Every other operation documented in OpenAPI MUST reject unauthenticated
/// requests (and requests carrying a forged `Extension<Principal>`) with 401.
pub(super) const PUBLIC_OPERATIONS: &[(Method, &str)] = &[
    (Method::GET, "/healthz"),
    (Method::GET, "/readyz"),
    (Method::GET, "/.well-known/apple-app-site-association"),
    (Method::GET, "/.well-known/assetlinks.json"),
    (Method::POST, "/api/v1/client-errors"),
    (Method::GET, "/api/v1/release-toggles"),
    // The import form with no company's names, so a client can prepare the file first.
    (Method::GET, "/api/v1/employees/import/form/general"),
    (Method::GET, "/api/v1/status/events"),
    (Method::GET, "/api/v1/status/evidence"),
    (Method::POST, "/api/v1/auth/otp/redeem"),
    (Method::POST, "/api/v1/auth/passkey/login/start"),
    (Method::POST, "/api/v1/auth/passkey/login/finish"),
    (Method::GET, "/api/v1/auth/passkeys/policy"),
    (Method::POST, "/api/v1/auth/device-login/start"),
    (Method::POST, "/api/v1/auth/device-login/poll"),
    (Method::POST, "/api/v1/auth/lost-phone"),
    (Method::POST, "/api/v1/auth/recovery/challenge"),
    (Method::POST, "/api/v1/auth/recovery/redeem"),
    (Method::POST, "/api/v1/auth/logout"),
    // Public storefront catalog & external webhook/ingress surfaces (not user-JWT auth).
    (Method::POST, "/api/v1/office/callback"),
    (Method::POST, "/api/v1/production/source-ingress"),
    (Method::POST, "/api/v1/storefront/inquiries"),
    (Method::GET, "/api/v1/storefront/listings"),
    (Method::GET, "/api/v1/storefront/listings/{id}"),
    (
        Method::GET,
        "/api/v1/storefront/listings/{id}/media/{media_id}",
    ),
    (Method::POST, "/api/v1/support/intake"),
];

pub(super) fn openapi_operations() -> Vec<OpenApiOp> {
    let mut ops: Vec<OpenApiOp> = Vec::new();
    let mut in_paths = false;
    let mut current_path: Option<String> = None;
    let mut in_security = false;
    for raw_line in OPENAPI_YAML.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line == "paths:" {
            in_paths = true;
            continue;
        }
        if in_paths && !line.is_empty() && !line.starts_with(' ') && !line.starts_with('#') {
            break;
        }
        if !in_paths {
            continue;
        }
        if let Some(path) = line.strip_prefix("  /").and_then(|r| r.strip_suffix(':')) {
            current_path = Some(format!("/{path}"));
            in_security = false;
            continue;
        }
        if let (Some(path), Some(rest)) = (&current_path, line.strip_prefix("    ")) {
            let method = match rest {
                "get:" => Some(Method::GET),
                "post:" => Some(Method::POST),
                "put:" => Some(Method::PUT),
                "patch:" => Some(Method::PATCH),
                "delete:" => Some(Method::DELETE),
                _ => None,
            };
            if let Some(method) = method {
                ops.push(OpenApiOp {
                    method,
                    path: path.clone(),
                    requires_bearer_auth: false,
                });
                in_security = false;
                continue;
            }
        }
        if let Some(op) = ops.last_mut() {
            if let Some(rest) = line.strip_prefix("      security:") {
                in_security = !rest.trim().starts_with("[]");
                continue;
            }
            if in_security {
                if let Some(after_six) = line.strip_prefix("      ") {
                    if after_six
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphabetic())
                    {
                        in_security = false;
                        continue;
                    }
                    if after_six.contains("bearerAuth") {
                        op.requires_bearer_auth = true;
                    }
                } else if !line.is_empty() {
                    in_security = false;
                }
            }
        }
    }
    ops
}

pub(super) fn materialize_path(template: &str) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let sample = match &after[..close] {
            "month" => "2026-10",
            "year" => "2026",
            "date" | "work_date" => "2026-10-01",
            "kind" | "object_type" | "objectType" | "domain" => "employee",
            "key" => "attendance.close.enabled",
            _ => "00000000-0000-4000-8000-000000000001",
        };
        out.push_str(sample);
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}
