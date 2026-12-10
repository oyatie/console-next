// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn every_router_mounting_principal_extension_handlers_wraps_with_request_context() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let backend_dir = manifest_dir.parent().unwrap();

    for (crate_name, rel_src, app_crate_ident) in [
        (
            "governance-rest",
            "crates/governance/rest/src",
            "console_governance_rest",
        ),
        (
            "authz-rest",
            "crates/platform/authz-rest/src",
            "console_platform_authz_rest",
        ),
        (
            "identity-rest",
            "crates/identity/rest/src",
            "console_identity_rest",
        ),
    ] {
        let src_dir = backend_dir.join(rel_src);
        let mut files = Vec::new();
        collect_rs_files(&src_dir, &mut files);

        let mut extension_files = Vec::new();
        let mut exported_routers = Vec::new();
        for file in &files {
            let source = fs::read_to_string(file).unwrap();
            if source.contains("Extension<Principal>") {
                extension_files.push(file.clone());
            }
            for line in source.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with("pub fn ") && trimmed.contains("-> Router") {
                    exported_routers.push((file.clone(), trimmed.to_owned()));
                }
            }
        }
        assert!(
            !extension_files.is_empty(),
            "{crate_name} must contain handlers extracting Extension<Principal>"
        );
        assert_eq!(
            exported_routers.len(),
            1,
            "{crate_name} must export exactly one Router constructor so no unwrapped sub-router can leak: {exported_routers:?}"
        );
        assert!(
            exported_routers[0].0.ends_with("lib.rs")
                && exported_routers[0].1.starts_with("pub fn router("),
            "{crate_name} exported unexpected router constructor: {:?}",
            exported_routers[0]
        );

        let lib_rs = fs::read_to_string(src_dir.join("lib.rs")).unwrap();
        let router_body = lib_rs
            .split("pub fn router(")
            .nth(1)
            .expect("lib.rs must define pub fn router");
        assert!(
            router_body.contains("console_platform_request_context::with_request_context("),
            "{crate_name}::router must wrap all routes with console_platform_request_context::with_request_context"
        );

        let mut app_route_files = Vec::new();
        collect_rs_files(&manifest_dir.join("src/routes"), &mut app_route_files);
        let mut mounted_via_router = false;
        for file in app_route_files {
            let source = fs::read_to_string(&file).unwrap();
            if source.contains(&format!("{app_crate_ident}::router(")) {
                mounted_via_router = true;
            }
            assert!(
                !source.contains(&format!("{app_crate_ident}::routes")),
                "{} must not mount raw handlers from {app_crate_ident} outside ::router()",
                file.display()
            );
        }
        assert!(
            mounted_via_router,
            "console-app routes must mount {app_crate_ident}::router(...)"
        );
    }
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
async fn unauthenticated_and_forged_principal_extension_requests_are_rejected_with_401() {
    let app = test_app_router();
    let forged = Principal::new(
        UserId::new(),
        OrgId::one(),
        BTreeSet::from([Role::SuperAdmin]),
        BranchScope::All,
    )
    .with_tenant_ops(true);

    let targets: Vec<(Method, &str)> = vec![
        // identity-rest routes trusting Extension<Principal>
        (Method::GET, "/api/v1/users/me"),
        (Method::GET, "/api/v1/me/authz"),
        (Method::GET, "/api/v1/me/workspace"),
        (Method::GET, "/api/v1/me/access-log"),
        (Method::GET, "/api/v1/me/employee-views"),
        (Method::GET, "/api/v1/users"),
        (Method::GET, "/api/v1/directory/people"),
        (Method::GET, "/api/v1/regions"),
        (Method::GET, "/api/v1/branches"),
        (Method::GET, "/api/v1/console/rollout"),
        (Method::GET, "/api/v1/policy/roles"),
        (Method::GET, "/api/v1/policy/features"),
        (Method::GET, "/api/v1/policy/assignments"),
        (Method::GET, "/api/v1/policy/audit-events"),
        // authz-rest (Cedar Policy Studio) routes trusting Extension<Principal>
        (Method::GET, "/api/v1/policy/catalog"),
        (Method::GET, "/api/v1/policy/drafts"),
        (Method::POST, "/api/v1/policy/authorize"),
        (Method::POST, "/api/v1/policy/authorize/bulk"),
        (Method::POST, "/api/v1/policy/simulate"),
        (Method::GET, "/api/v1/policy/decisions"),
        #[cfg(feature = "governance")]
        (Method::POST, "/api/v1/governance/overrides"),
        #[cfg(feature = "governance")]
        (Method::POST, "/api/v1/governance/approvals"),
        #[cfg(feature = "governance")]
        (Method::POST, "/api/v1/governance/approvals/decide"),
        #[cfg(feature = "governance")]
        (Method::POST, "/api/v1/governance/lifecycle/transitions"),
        #[cfg(feature = "governance")]
        (Method::POST, "/api/v1/governance/lifecycle/preflight"),
    ];

    for (method, path) in targets {
        for with_forged_extension in [false, true] {
            let mut req = Request::builder()
                .method(method.clone())
                .uri(path)
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap();
            if with_forged_extension {
                req.extensions_mut().insert(forged.clone());
            }
            let response = app.clone().oneshot(req).await.unwrap();
            assert_eq!(
                response.status(),
                StatusCode::UNAUTHORIZED,
                "{method} {path} (forged_extension={with_forged_extension}) must be rejected by auth middleware before reaching handler"
            );
        }
    }
}
