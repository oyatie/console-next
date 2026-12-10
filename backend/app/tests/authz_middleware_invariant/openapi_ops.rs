// SPDX-License-Identifier: LicenseRef-Proprietary
use http::Method;

const OPENAPI_YAML: &str = include_str!("../../../openapi/openapi.yaml");

/// Explicit allow-list of intentionally public (unauthenticated) endpoints.
/// Every other operation documented in OpenAPI MUST reject unauthenticated
/// requests (and requests carrying a forged `Extension<Principal>`) with 401.
pub(super) const PUBLIC_PATHS: &[&str] = &[
    "/healthz",
    "/readyz",
    "/metrics",
    "/openapi/openapi.yaml",
    "/.well-known/apple-app-site-association",
    "/.well-known/assetlinks.json",
    "/api/v1/client-errors",
    "/api/v1/release-toggles",
    "/api/v1/status/events",
    "/api/v1/status/evidence",
    "/api/v1/auth/otp/redeem",
    "/api/v1/auth/passkey/login/start",
    "/api/v1/auth/passkey/login/finish",
    "/api/v1/auth/passkey/register/start",
    "/api/v1/auth/passkey/register/finish",
    "/api/v1/auth/passkeys/policy",
    "/api/v1/auth/device-login/start",
    "/api/v1/auth/device-login/poll",
    "/api/v1/auth/recovery/contact",
    "/api/v1/auth/recovery/challenge",
    "/api/v1/auth/recovery/redeem",
    "/api/v1/auth/logout",
    "/api/v1/auth/refresh",
    "/api/v1/auth/session",
    "/api/v1/access/invites/preview",
    // Public storefront catalog & external webhook/ingress surfaces (not user-JWT auth).
    "/api/v1/office/callback",
    "/api/v1/production/source-ingress",
    "/api/v1/storefront/inquiries",
    "/api/v1/storefront/listings",
    "/api/v1/storefront/listings/{id}",
    "/api/v1/storefront/listings/{id}/media/{media_id}",
    "/api/v1/support/intake",
];

pub(super) fn openapi_operations() -> Vec<(Method, String)> {
    let mut ops = Vec::new();
    let mut in_paths = false;
    let mut current_path: Option<String> = None;
    for line in OPENAPI_YAML.lines() {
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
            if let Some(m) = method {
                ops.push((m, path.clone()));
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
