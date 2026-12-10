// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "authz_middleware_invariant/body_check.rs"]
mod body_check;
#[path = "authz_middleware_invariant/openapi_ops.rs"]
mod openapi_ops;
#[path = "authz_middleware_invariant/static_scan.rs"]
mod static_scan;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use axum::body::Body;
use console_app::{AppConfig, AppRole, AppState, DatabaseDependency, build_router};
use console_kernel_core::{BranchScope, OrgId, UserId};
use console_platform_authz::{Principal, Role};
use http::{Method, Request, StatusCode};
use p256::ecdsa::SigningKey;
use p256::elliptic_curve::Generate;
use p256::pkcs8::{EncodePrivateKey, EncodePublicKey, LineEnding};
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

/// Authenticated endpoints that verify bearer tokens inside the handler (NOT via
/// `Extension<Principal>`) so Axum's `Json<T>` or `WebSocketUpgrade` extractor
/// rejects an empty `{}`/non-WS probe with 422/400 before the handler runs.
/// Keyed by `(Method, path, StatusCode)`. None live in an `Extension<Principal>` crate.
const EXTRACTOR_FIRST_NON_PRINCIPAL_PATHS: &[(Method, &str, StatusCode)] = &[
    (
        Method::POST,
        "/api/v1/auth/admin/credential-reset",
        StatusCode::UNPROCESSABLE_ENTITY,
    ),
    (
        Method::POST,
        "/api/v1/auth/admin/otp/issue",
        StatusCode::UNPROCESSABLE_ENTITY,
    ),
    (
        Method::POST,
        "/api/v1/auth/device-login/approve",
        StatusCode::UNPROCESSABLE_ENTITY,
    ),
    (
        Method::POST,
        "/api/v1/auth/device-login/approve-session",
        StatusCode::UNPROCESSABLE_ENTITY,
    ),
    (
        Method::POST,
        "/api/v1/auth/passkey/register/finish",
        StatusCode::UNPROCESSABLE_ENTITY,
    ),
    (
        Method::POST,
        "/api/v1/auth/passkey/step-up/start",
        StatusCode::UNPROCESSABLE_ENTITY,
    ),
    (
        Method::POST,
        "/api/v1/auth/privacy-consent/accept",
        StatusCode::UNPROCESSABLE_ENTITY,
    ),
    (
        Method::PUT,
        "/api/v1/auth/recovery/contact",
        StatusCode::UNPROCESSABLE_ENTITY,
    ),
    (
        Method::POST,
        "/api/v1/group-admin/tenant-context",
        StatusCode::UNPROCESSABLE_ENTITY,
    ),
    (
        Method::POST,
        "/api/v1/group-admin/tenant-context/exit",
        StatusCode::UNPROCESSABLE_ENTITY,
    ),
    (Method::GET, "/api/v1/ws", StatusCode::BAD_REQUEST),
];

#[test]
fn every_crate_extracting_principal_extension_wraps_its_routers() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let backend_dir = manifest_dir.parent().unwrap();
    let crates = static_scan::crates_extracting_principal(backend_dir);
    assert!(
        crates.len() >= 8,
        "expected dynamic scan to discover all Extension<Principal> crates; found {:?}",
        crates.keys().collect::<Vec<_>>()
    );

    let mut app_src_files = Vec::new();
    static_scan::collect_rs_files(&manifest_dir.join("src"), &mut app_src_files);

    for (crate_rel, crate_dir) in &crates {
        let mut files = Vec::new();
        static_scan::collect_rs_files(&crate_dir.join("src"), &mut files);
        let uses_option_extension = files.iter().any(|f| {
            static_scan::has_optional_principal_extension(&fs::read_to_string(f).unwrap())
        });

        if crate_rel == "crates/hr/rest" {
            assert!(
                !uses_option_extension,
                "crates/hr/rest raw sub-routers must not use Option<Extension<Principal>>"
            );
            let people_rs = fs::read_to_string(manifest_dir.join("src/routes/people.rs")).unwrap();
            assert!(
                people_rs.contains("with_request_context(\n            console_hr_rest::")
                    || people_rs.contains("with_request_context("),
                "routes/people.rs must wrap console_hr_rest sub-routers with with_request_context"
            );
            continue;
        }
        if crate_rel == "app" {
            continue;
        }

        let mut router_fns = Vec::new();
        for file in &files {
            let source = fs::read_to_string(file).unwrap();
            router_fns.extend(static_scan::extract_stateless_router_fns(file, &source));
        }
        assert!(
            !router_fns.is_empty(),
            "{crate_rel} extracts Extension<Principal> but has no stateless -> Router constructor"
        );

        let mut verified_subrouters = BTreeSet::new();
        for func in router_fns.iter().filter(|f| f.visibility == "pub(crate)") {
            body_check::verify_wrapped_router_body(crate_rel, func, &verified_subrouters);
            if let Some(stem) = func.file.file_stem().and_then(|s| s.to_str()) {
                verified_subrouters.insert(format!("{stem}::{}", func.name));
                if let Some(parent) = func
                    .file
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                {
                    verified_subrouters.insert(format!("{parent}::{stem}::{}", func.name));
                }
            }
            verified_subrouters.insert(func.name.clone());
        }
        for func in router_fns.iter().filter(|f| f.visibility == "pub") {
            body_check::verify_wrapped_router_body(crate_rel, func, &verified_subrouters);
        }

        if uses_option_extension {
            let crate_ident = crate_ident_from_toml(&crate_dir.join("Cargo.toml"));
            let mut mounted_via_router = false;
            for file in &app_src_files {
                let source = fs::read_to_string(file).unwrap();
                if source.contains(&format!("{crate_ident}::router(")) {
                    mounted_via_router = true;
                }
                assert!(
                    !source.contains(&format!("{crate_ident}::routes")),
                    "{} must not mount raw routes from {crate_ident} outside ::router()",
                    file.display()
                );
            }
            assert!(
                mounted_via_router,
                "console-app must mount {crate_ident}::router(...)"
            );
        }
    }
}

fn crate_ident_from_toml(cargo_toml: &Path) -> String {
    for line in fs::read_to_string(cargo_toml).unwrap().lines() {
        if let Some(name) = line
            .trim()
            .strip_prefix("name = \"")
            .and_then(|r| r.strip_suffix('"'))
        {
            return name.replace('-', "_");
        }
    }
    panic!("missing package name in {}", cargo_toml.display());
}

fn test_app_router() -> axum::Router {
    let key = SigningKey::generate();
    let private_pem = key.to_pkcs8_pem(LineEnding::LF).unwrap().to_string();
    let public_pem = key
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let lazy_pool = PgPoolOptions::new()
        .connect_lazy("postgres://127.0.0.1:1/never_connected")
        .unwrap();
    let config = AppConfig::from_pairs([
        ("CONSOLE_APP_ROLE", AppRole::Api.to_string()),
        ("CONSOLE_HTTP_ADDR", "127.0.0.1:0".to_owned()),
        ("CONSOLE_JWT_ISSUER", "middleware-invariant-test".to_owned()),
        ("CONSOLE_JWT_AUDIENCE", "console-api".to_owned()),
        ("CONSOLE_JWT_PUBLIC_KEY_PEM", public_pem),
        ("CONSOLE_JWT_PRIVATE_KEY_PEM", private_pem),
        ("CONSOLE_WEBAUTHN_RP_ID", "example.com".to_owned()),
        (
            "CONSOLE_WEBAUTHN_RP_ORIGIN",
            "https://auth.example.com".to_owned(),
        ),
    ])
    .unwrap();
    let state = AppState::new(config, DatabaseDependency::Postgres(lazy_pool)).unwrap();
    build_router(state)
}

#[tokio::test]
async fn every_non_public_route_rejects_unauthenticated_and_forged_principal_requests() {
    let app = test_app_router();
    let forged = Principal::new(
        UserId::new(),
        OrgId::one(),
        BTreeSet::from([Role::SuperAdmin]),
        BranchScope::All,
    )
    .with_tenant_ops(true);

    let ops = openapi_ops::openapi_operations();
    assert!(
        ops.len() >= 900,
        "expected full OpenAPI route sweep (>= 900 ops), got {}",
        ops.len()
    );
    for (method, path) in openapi_ops::PUBLIC_OPERATIONS {
        let op = ops
            .iter()
            .find(|op| op.method == *method && op.path == *path)
            .unwrap_or_else(|| {
                panic!("PUBLIC_OPERATIONS entry {method} {path} is not present in OpenAPI")
            });
        assert!(
            !op.requires_bearer_auth,
            "PUBLIC_OPERATIONS entry {method} {path} declares bearerAuth in OpenAPI"
        );
    }

    let mut rejected_401 = 0_usize;
    let mut violations = Vec::new();
    for op in ops {
        let (method, template) = (op.method, op.path);
        if openapi_ops::PUBLIC_OPERATIONS
            .iter()
            .any(|(m, p)| *m == method && *p == template.as_str())
        {
            continue;
        }
        let uri = openapi_ops::materialize_path(&template);
        let expected_extractor_reject = EXTRACTOR_FIRST_NON_PRINCIPAL_PATHS
            .iter()
            .find(|(m, p, _)| *m == method && *p == template.as_str())
            .map(|(_, _, code)| *code);
        for with_forged in [false, true] {
            let mut req = Request::builder()
                .method(method.clone())
                .uri(&uri)
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap();
            if with_forged {
                req.extensions_mut().insert(forged.clone());
            }
            let status = app.clone().oneshot(req).await.unwrap().status();
            match status {
                StatusCode::UNAUTHORIZED => {
                    if !with_forged {
                        rejected_401 += 1;
                    }
                }
                code if Some(code) == expected_extractor_reject => {}
                StatusCode::NOT_FOUND if !cfg!(feature = "full") => {}
                other => violations.push(format!(
                    "{method} {template} (uri={uri}, forged={with_forged}) -> {other}"
                )),
            }
        }
    }

    assert!(
        violations.is_empty(),
        "non-public routes did not answer 401 ({} violation(s)):\n{}",
        violations.len(),
        violations.join("\n")
    );
    let min_expected = if cfg!(feature = "full") { 900 } else { 400 };
    assert!(
        rejected_401 >= min_expected,
        "expected at least {min_expected} non-public routes returning 401, saw {rejected_401}"
    );
}
