//! The MVP build (docs/ops/mvp-build.md) serves no route of a module compiled
//! out of it: an authenticated GET answers 404, with or without the SPA
//! fallback, while the MVP surface on the same router still answers. Each probe
//! is compiled in only when its module's feature is off, so the file holds in
//! every feature combination and is empty under `full`.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use console_app::{
    AppConfig, AppRole, AppState, CONFIGURED_ROUTE_SURFACES, DatabaseDependency, build_router,
};
use console_kernel_core::OrgId;
use console_platform_auth::{AccessTokenInput, JwtIssuer, JwtSettings};
use http::{Request, StatusCode, header};
use p256::ecdsa::SigningKey;
use p256::elliptic_curve::Generate;
use p256::pkcs8::{EncodePrivateKey, EncodePublicKey, LineEnding};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;

type TestError = Box<dyn std::error::Error + Send + Sync>;

const ISSUER: &str = "console-platform-auth";
const AUDIENCE: &str = "console-api";

#[cfg(feature = "mvp")]
#[test]
fn mvp_includes_the_promoted_route_surfaces() {
    for surface_name in [
        "payroll",
        "leave",
        "inbox",
        "benefit",
        "compliance-catalog",
        "sales-internal",
        "equipment-3r",
        "inspection",
        "notices",
        if cfg!(feature = "support") {
            "support"
        } else {
            "support-desk"
        },
        "evaluation",
        "calendar",
        "consulting",
        "collaboration",
        "reporting-boards",
    ] {
        assert!(
            CONFIGURED_ROUTE_SURFACES
                .iter()
                .any(|s| s.name == surface_name),
            "mvp must include {surface_name} route surface"
        );
    }
}

/// (module feature, its route surface name, a GET path it serves when compiled in).
const COMPILED_OUT: &[(&str, &str, &str)] = &[
    #[cfg(not(feature = "compliance"))]
    (
        "compliance",
        "compliance",
        "/api/v1/audit-streams/ceo-covert/events",
    ),
    #[cfg(not(feature = "compliance"))]
    (
        "compliance",
        "compliance",
        "/api/v1/location-consents/ledger.csv",
    ),
    #[cfg(not(feature = "polls"))]
    ("polls", "collaboration", "/api/v1/collaboration/polls"),
    #[cfg(not(feature = "reporting"))]
    ("reporting", "reporting", "/api/v1/ops/summary"),
    #[cfg(not(feature = "reporting-boards"))]
    ("reporting-boards", "reporting-boards", "/api/v1/kpi"),
    #[cfg(not(feature = "sales-internal"))]
    ("sales-internal", "sales-internal", "/api/v1/sales/listings"),
    #[cfg(not(feature = "sales"))]
    ("sales", "sales", "/api/v1/storefront/listings"),
    #[cfg(not(feature = "attendance"))]
    ("attendance", "attendance", "/api/v1/attendance/exceptions"),
    #[cfg(not(feature = "payroll"))]
    ("payroll", "payroll", "/api/v1/payroll/runs"),
    #[cfg(not(feature = "leave"))]
    ("leave", "leave", "/api/v2/me/leave"),
    #[cfg(not(feature = "inbox"))]
    ("inbox", "inbox", "/api/v1/me/inbox-docs"),
    #[cfg(not(feature = "inventory"))]
    ("inventory", "inventory", "/api/v1/inventory/items"),
    #[cfg(not(feature = "workorder"))]
    ("workorder", "workorder", "/api/v1/work-orders"),
    #[cfg(not(feature = "dispatch"))]
    ("dispatch", "dispatch", "/api/v1/console/dispatch/queue"),
    #[cfg(not(feature = "financial"))]
    (
        "financial",
        "financial",
        "/api/v1/financial/purchase-requests",
    ),
    #[cfg(not(feature = "mail"))]
    ("mail", "comms", "/api/v1/mail/account"),
    #[cfg(not(feature = "workspace"))]
    (
        "workspace",
        "workflow-studio",
        "/api/v1/workflow-studio/catalog",
    ),
];

fn router(
    pool: PgPool,
    public_pem: String,
    web_dist: Option<&std::path::Path>,
    approvals: bool,
) -> Result<axum::Router, TestError> {
    let mut pairs = vec![
        ("CONSOLE_APP_ROLE", AppRole::Api.to_string()),
        ("CONSOLE_HTTP_ADDR", "127.0.0.1:0".to_owned()),
        (
            "CONSOLE_RELEASE_TOGGLES",
            if approvals { "approvals" } else { "" }.to_owned(),
        ),
        ("CONSOLE_JWT_ISSUER", ISSUER.to_owned()),
        ("CONSOLE_JWT_AUDIENCE", AUDIENCE.to_owned()),
        ("CONSOLE_JWT_PUBLIC_KEY_PEM", public_pem),
    ];
    if let Some(dist) = web_dist {
        pairs.push(("CONSOLE_WEB_DIST", dist.display().to_string()));
    }
    let config = AppConfig::from_pairs(pairs)?;
    Ok(build_router(AppState::new(
        config,
        DatabaseDependency::Postgres(pool),
    )?))
}

async fn admin_token(
    pool: &PgPool,
    private_pem: &str,
    public_pem: &str,
) -> Result<String, TestError> {
    let branch = console_platform_test_support::seed_branch(pool, "MVP region", "MVP branch").await;
    let user = console_platform_test_support::seed_user(pool, "MVP admin", "ADMIN", branch).await;
    let issuer = JwtIssuer::from_es256_pem(
        JwtSettings {
            issuer: ISSUER.to_owned(),
            audience: AUDIENCE.to_owned(),
            access_token_ttl: Duration::minutes(15),
        },
        private_pem.as_bytes(),
        public_pem.as_bytes(),
    )?;
    Ok(console_platform_test_support::issue_session_token(
        pool,
        &issuer,
        AccessTokenInput {
            subject: user,
            org_id: OrgId::one(),
            roles: vec!["ADMIN".to_owned()],
            branches: vec![branch],
            platform: false,
            support: None,
            read_only: false,
            display_name: None,
            feature_grants: Vec::new(),
            authz_subject_version: 0,
            authz_policy_version: 0,
            session_generation: 0,
            issued_at: OffsetDateTime::now_utc(),
        },
        None,
        vec![],
    )
    .await)
}

async fn get(
    router: &axum::Router,
    uri: &str,
    token: &str,
) -> Result<(StatusCode, String), TestError> {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())?,
        )
        .await?;
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await?;
    Ok((status, String::from_utf8_lossy(&body).into_owned()))
}

// Two names on purpose: the database runner runs a test under the default
// features the release image ships only when the `full` build lacks it.
#[cfg(feature = "full")]
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn compiled_out_module_routes_answer_404_and_mvp_routes_answer(
    pool: PgPool,
) -> Result<(), TestError> {
    build_surface(pool).await
}

#[cfg(not(feature = "full"))]
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_shipped_build_answers_404_off_its_modules_and_lists_readiness_by_its_routes(
    pool: PgPool,
) -> Result<(), TestError> {
    build_surface(pool).await
}

async fn build_surface(pool: PgPool) -> Result<(), TestError> {
    let signing_key = SigningKey::generate();
    let private_pem = signing_key.to_pkcs8_pem(LineEnding::LF)?.to_string();
    let public_pem = signing_key
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)?;
    let token = admin_token(&pool, &private_pem, &public_pem).await?;
    let runtime = console_platform_test_support::runtime_role_pool(&pool).await;

    // Production serves the SPA as the fallback: a compiled-out API path must
    // still be a JSON 404, never index.html.
    let dist = std::env::temp_dir().join(format!("mvp-dist-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dist)?;
    std::fs::write(dist.join("index.html"), "<!doctype html><title>spa</title>")?;
    let dist: Arc<std::path::Path> = dist.into();

    for (web_dist, approvals) in [(None, false), (Some(&*dist), true)] {
        let app = router(runtime.clone(), public_pem.clone(), web_dist, approvals)?;
        // Control: the MVP org surface is mounted on this very router.
        let (status, body) = get(&app, "/api/v1/org-units", &token).await?;
        assert_ne!(status, StatusCode::NOT_FOUND, "MVP route missing: {body}");
        let (status, body) = get(&app, "/api/v1/onboarding/modules", &token).await?;
        assert_eq!(status, StatusCode::OK, "{body}");
        let modules: serde_json::Value = serde_json::from_str(&body)?;
        assert!(modules.as_array().is_some_and(|modules| {
            modules
                .iter()
                .any(|m| m["key"] == "payroll" && m["ready"] == cfg!(feature = "payroll"))
        }));
        for (key, ready) in [
            ("approvals", approvals),
            (
                "approval_submission",
                approvals && cfg!(feature = "workspace"),
            ),
            ("personal_location", cfg!(feature = "compliance")),
            // This tenant has no work-orders module, which serves dispatch offers.
            ("dispatch_offers", false),
        ] {
            assert!(
                modules.as_array().is_some_and(|items| items
                    .iter()
                    .any(|item| item["key"] == key && item["ready"] == ready)),
                "{key} readiness must match this binary, its release toggle and the tenant's modules"
            );
        }
        for (path, compiled) in [
            (
                "/api/v1/location-consent/status",
                cfg!(feature = "compliance"),
            ),
            (
                "/api/v1/me/dispatch-offers",
                cfg!(feature = "workorder-dispatch"),
            ),
            (
                "/api/v1/workflow-studio/submittable-definitions",
                cfg!(feature = "workspace"),
            ),
        ] {
            let (status, _) = get(&app, path, &token).await?;
            assert_eq!(
                status == StatusCode::NOT_FOUND,
                !compiled,
                "{path}: {status}"
            );
        }
        #[cfg(feature = "mvp")]
        {
            let (status, body) = get(&app, "/api/v1/payroll/payslips/me", &token).await?;
            assert_eq!(status, StatusCode::OK, "{body}");
            let (status, body) = get(&app, "/api/v1/me/inbox-docs?filter=payslip", &token).await?;
            assert_eq!(status, StatusCode::OK, "{body}");
            let (status, body) = get(&app, "/api/v2/leave/requests", &token).await?;
            assert_eq!(status, StatusCode::OK, "{body}");
            let (status, body) = get(&app, "/api/v2/me/leave", &token).await?;
            assert_ne!(
                status,
                StatusCode::NOT_FOUND,
                "leave self route missing: {body}"
            );
        }
        for (module, _, path) in COMPILED_OUT {
            let (status, body) = get(&app, path, &token).await?;
            assert_eq!(
                status,
                StatusCode::NOT_FOUND,
                "{module} is compiled out, so {path} must 404 (spa={}): {body}",
                web_dist.is_some()
            );
            assert!(
                !body.contains("<!doctype html>"),
                "{path} fell through to the SPA"
            );
        }
    }
    std::fs::remove_dir_all(&*dist)?;
    Ok(())
}

#[test]
fn compiled_out_modules_list_no_route_surface() {
    for (module, surface_name, _) in COMPILED_OUT {
        assert!(
            !CONFIGURED_ROUTE_SURFACES
                .iter()
                .any(|surface| surface.name == *surface_name),
            "{module} is compiled out but still lists a route surface"
        );
    }
}
